//! Thin IPC layer: parse input, call `horus-core`, map the result.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use horus_core::connectors::{ConnectorStatus, VKLASS_SOURCE_ID};
use horus_core::domain::{
    self, mail_since, BackupInfo, ClipboardGuard, EditingSessions, FileEntry, FolderSummary,
    KeyInput, KeyKind, KeySummary, KeyUpdate, MailMessage, MailNotification, MailStatus,
    OrganizerEvent, PageState, PageSummary, ProjectSummary, ScheduleChange, Secret, SourceSummary,
    Workspace, STATUS_NEEDS_AUTH, STATUS_SYNCING,
};
use horus_core::projects::{self as plain_projects, ProjectStore};
use horus_core::vault::{self, RecoveryKey};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::connector_host::{Connectors, SourceSpec};
use crate::error::{ErrorCode, IpcError};
use crate::session::{Begin, Busy, Session};

pub(crate) type IpcResult<T> = Result<T, IpcError>;

/// The largest picture a drop may carry into a page (matches the editor).
const MAX_DROPPED_IMAGE_BYTES: usize = 1_500_000;

/// Reminders tick on a fixed cadence: minute precision, not env-tunable.
const REMINDER_TICK: Duration = Duration::from_secs(45);
/// How many rows of the schedule_changes table the on-start summary reads.
const SUMMARY_MAX_CHANGES: usize = 10;
/// The settings key holding when the last on-start summary was shown.
const REMINDER_LAST_SUMMARY: &str = "reminder_last_summary";

/// How long a project summary is reused, even when the folder did not change.
const SUMMARY_TTL: Duration = Duration::from_secs(30);

/// One cached folder walk, tagged with the folder's own modification time.
/// Shared as an `Arc`, so the summary does not clone the file list it drops.
struct CachedSummary {
    folder_modified_ms: Option<i64>,
    at: Instant,
    summary: Arc<FolderSummary>,
}

/// Lock status lives in `session`: it holds the open workspace only while
/// unlocked, so while locked no data command can reach anything.
pub struct AppState {
    data_dir: PathBuf,
    /// Shared so the door's transports, on their own threads, see a lock at once.
    session: Arc<Session<Workspace>>,
    /// The connector processes and their status.
    pub connectors: Connectors,
    /// One background poll loop per unlocked session.
    scheduler: AtomicBool,
    /// Mail has its own slower/faster cadence than the schedule.
    mail_scheduler: AtomicBool,
    /// Gmail has its own faster cadence and may coalesce overlapping syncs.
    gmail_scheduler: AtomicBool,
    gmail_inflight: AtomicBool,
    /// Reminders tick on a fixed one-minute cadence while unlocked.
    reminders_scheduler: AtomicBool,
    /// The plain Projects store: readable and writable while the vault is locked.
    projects: Arc<Mutex<ProjectStore>>,
    /// Tells the window that the project graph should be redrawn.
    project_changed: Arc<dyn Fn() + Send + Sync>,
    /// Folder walks, so a dashboard refresh does not re-walk every project.
    summaries: Mutex<HashMap<Uuid, CachedSummary>>,
    /// One gate per project: a second request for the same walk waits for the
    /// one already running instead of starting another.
    walks: Mutex<HashMap<Uuid, Arc<tauri::async_runtime::Mutex<()>>>>,
    /// Set while a window close waits for the webview to save its edits.
    pub close_pending: AtomicBool,
    /// The door's two transports, while at least one app is paired.
    door: Mutex<Option<crate::door_server::Door>>,
    /// The last secret copied from Keys, so lock and the 30-second timer can
    /// take it back off the clipboard.
    clipboard: Mutex<ClipboardGuard>,
    /// Document editing sessions (a decrypted copy open in an editor).
    documents: Mutex<EditingSessions>,
    /// Documents being edited in Horus itself, so an external session and the
    /// in-Horus editor never fight over the same file.
    horus_editor_sessions: Mutex<std::collections::HashSet<Uuid>>,
    /// Tells the window that a document or its versions changed.
    document_changed: Arc<dyn Fn() + Send + Sync>,
    /// True while the Documents screen is on top, so a drop imports documents
    /// rather than adding a project or a picture.
    documents_drop_target: AtomicBool,
    /// Idle timer, system lock source, backup destination and its status.
    pub(crate) hardening: crate::hardening::Hardening,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        app: Option<tauri::AppHandle>,
        connectors: Connectors,
    ) -> horus_core::Result<Self> {
        let projects = ProjectStore::open(&data_dir)?;
        let project_changed: Arc<dyn Fn() + Send + Sync> = match app.clone() {
            Some(handle) => Arc::new(move || {
                use tauri::Emitter;
                let _ = handle.emit("horus-projects-changed", ());
            }),
            None => Arc::new(|| {}),
        };
        let document_changed: Arc<dyn Fn() + Send + Sync> = match app.clone() {
            Some(handle) => Arc::new(move || {
                use tauri::Emitter;
                let _ = handle.emit("horus-documents-changed", ());
            }),
            None => Arc::new(|| {}),
        };
        // The second backup folder's path is also mirrored in a plain file, so
        // a locked app can list and restore from it before the vault opens.
        let hardening = crate::hardening::Hardening::new();
        if let Some(folder) = crate::hardening::read_second_folder_hint(&data_dir) {
            hardening
                .settings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .second_folder = Some(folder);
        }
        Ok(Self {
            data_dir,
            session: Arc::new(Session::new()),
            connectors,
            scheduler: AtomicBool::new(false),
            mail_scheduler: AtomicBool::new(false),
            gmail_scheduler: AtomicBool::new(false),
            gmail_inflight: AtomicBool::new(false),
            reminders_scheduler: AtomicBool::new(false),
            projects: Arc::new(Mutex::new(projects)),
            project_changed,
            summaries: Mutex::new(HashMap::new()),
            walks: Mutex::new(HashMap::new()),
            close_pending: AtomicBool::new(false),
            door: Mutex::new(None),
            clipboard: Mutex::new(ClipboardGuard::new()),
            documents: Mutex::new(EditingSessions::new()),
            horus_editor_sessions: Mutex::new(std::collections::HashSet::new()),
            document_changed,
            documents_drop_target: AtomicBool::new(false),
            hardening,
        })
    }

    /// The document editing sessions, for the commands and their watchers.
    pub(crate) fn documents_sessions(&self) -> std::sync::MutexGuard<'_, EditingSessions> {
        self.documents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The documents open in Horus's own Markdown editor.
    pub(crate) fn horus_editor_sessions(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashSet<Uuid>> {
        self.horus_editor_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tell the window that a document changed.
    pub(crate) fn notify_document_changed(&self) {
        (self.document_changed)();
    }

    /// The window says whether the Documents screen is on top, so a drop knows
    /// where its files should go. A boolean, never a path.
    pub fn set_documents_drop_target(&self, active: bool) {
        self.documents_drop_target.store(active, Ordering::SeqCst);
    }

    pub fn documents_drop_target(&self) -> bool {
        self.documents_drop_target.load(Ordering::SeqCst)
    }

    /// Import files dropped onto the Documents section. Paths come from the
    /// operating system, never from the webview. Returns how many arrived, or
    /// `None` while locked.
    pub fn import_dropped_documents(&self, paths: &[PathBuf]) -> Option<usize> {
        if !self.session.is_unlocked() {
            return None;
        }
        let files: Vec<&PathBuf> = paths.iter().filter(|path| path.is_file()).collect();
        if files.is_empty() {
            return Some(0);
        }
        let mut imported = 0;
        for path in files {
            if self.with_workspace(|ws| ws.import_path(path, None)).is_ok() {
                imported += 1;
            }
        }
        if imported > 0 {
            self.notify_document_changed();
        }
        Some(imported)
    }

    /// The Keys clipboard guard, shared by the copy command, its timer and
    /// `vault_lock`.
    pub(crate) fn clipboard_guard(&self) -> std::sync::MutexGuard<'_, ClipboardGuard> {
        self.clipboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The plain Projects store. Unlike the vault it needs no unlock, because
    /// projects are the one unencrypted part of Horus.
    pub(crate) fn projects(&self) -> std::sync::MutexGuard<'_, ProjectStore> {
        self.projects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn projects_arc(&self) -> Arc<Mutex<ProjectStore>> {
        self.projects.clone()
    }

    /// Run `f` on the plain store and turn its error into an IPC error.
    pub(crate) fn with_projects<T>(
        &self,
        f: impl FnOnce(&mut ProjectStore) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        Ok(f(&mut self.projects())?)
    }

    /// Reopen `projects.db`, e.g. after restoring a backup.
    pub(crate) fn reopen_projects(&self) -> IpcResult<()> {
        let mut guard = self.projects();
        let fresh = ProjectStore::open(&self.data_dir)?;
        *guard = fresh;
        Ok(())
    }

    /// The Projects mirror count, used to keep the door running while locked.
    pub(crate) fn mirror_app_count(&self) -> i64 {
        plain_projects::mirror_active_count(self.projects().conn()).unwrap_or(0)
    }

    /// Copy one app's row into the Projects mirror. Called with the vault
    /// session already held, so the mirror update happens in the same critical
    /// section as the vault write. Errors are returned, never swallowed: a
    /// mirror that fell behind would leave a revoked token working while the
    /// vault is locked.
    pub(crate) fn mirror_app(
        &self,
        workspace: &Workspace,
        app: &horus_core::door::App,
    ) -> horus_core::Result<()> {
        let store = self.projects();
        plain_projects::mirror_put_with_hash(store.conn(), app, workspace.store().conn())
    }

    /// Resync the Projects mirror and move projects out of the vault the first
    /// time. Runs right after an unlock. Takes the session first and the plain
    /// store second, the order every other path uses.
    pub(crate) fn prepare_projects_after_unlock(&self) -> IpcResult<()> {
        let outcome = self.session.with(|ws| {
            let mut projects = self.projects();
            plain_projects::mirror_sync(projects.conn_mut(), ws.store().conn())
                .and_then(|()| plain_projects::migrate_from_vault(ws, &mut projects))
        });
        match outcome {
            Some(Ok(outcome)) => {
                if outcome.ran {
                    eprintln!(
                        "horus: moved {} projects, {} folders and {} tours into projects.db",
                        outcome.projects_copied, outcome.folders_copied, outcome.tours_copied
                    );
                }
                Ok(())
            }
            Some(Err(error)) => Err(IpcError::from(error)),
            None => Err(IpcError::locked()),
        }
    }

    /// The unlocked workspace session, for commands.
    pub(crate) fn session(&self) -> &Session<Workspace> {
        &self.session
    }

    /// A share of the session, for the door's transports.
    pub(crate) fn session_arc(&self) -> Arc<Session<Workspace>> {
        self.session.clone()
    }

    /// The vault's folder on this device.
    pub(crate) fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// Start or stop the door's transports to match whether any app is paired.
    ///
    /// The door runs whenever Horus runs and at least one app is paired: the
    /// count comes from the vault while it is unlocked and from the Projects
    /// mirror while it is locked. Locking does not stop the door if mirrored
    /// apps exist; it only drops every capability except Projects, which the
    /// service already enforces.
    pub fn sync_door_transports(&self) {
        let paired = self
            .session
            .with(|ws| horus_core::door::apps::active_count(ws.store().conn()).unwrap_or(0))
            .unwrap_or_else(|| self.mirror_app_count())
            > 0;
        let mut door = self
            .door
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if paired {
            if door.is_none() {
                let backend: Arc<dyn horus_core::door::Backend> =
                    Arc::new(crate::door_backend::SessionBackend::new(
                        self.session_arc(),
                        self.projects_arc(),
                        self.project_changed.clone(),
                        self.data_dir.clone(),
                    ));
                *door = Some(crate::door_server::start(self.data_dir.clone(), backend));
            }
        } else if let Some(running) = door.take() {
            drop(door);
            running.stop();
        }
    }

    /// Stop the door's transports, e.g. on lock or quit.
    pub fn stop_door_transports(&self) {
        let running = self
            .door
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(running) = running {
            running.stop();
        }
    }

    /// A cached walk, valid while the folder's own mtime is unchanged and the
    /// 30 seconds are not up.
    fn cached_summary(
        &self,
        project_id: Uuid,
        folder_modified_ms: Option<i64>,
    ) -> Option<Arc<FolderSummary>> {
        self.summaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&project_id)
            .filter(|c| c.folder_modified_ms == folder_modified_ms && c.at.elapsed() < SUMMARY_TTL)
            .map(|c| c.summary.clone())
    }

    /// The gate a walk of this project holds, so callers queue instead of
    /// walking the same folder twice at once.
    fn walk_gate(&self, project_id: Uuid) -> Arc<tauri::async_runtime::Mutex<()>> {
        self.walks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(project_id)
            .or_insert_with(|| Arc::new(tauri::async_runtime::Mutex::new(())))
            .clone()
    }

    /// Drop a cached walk: the project now points at another folder.
    fn forget_summary(&self, project_id: Uuid) {
        self.summaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&project_id);
        self.walks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&project_id);
    }

    fn forget_summaries(&self) {
        self.summaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    fn store_summary(
        &self,
        project_id: Uuid,
        folder_modified_ms: Option<i64>,
        summary: Arc<FolderSummary>,
    ) {
        self.summaries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                project_id,
                CachedSummary {
                    folder_modified_ms,
                    at: Instant::now(),
                    summary,
                },
            );
    }

    /// Whether the vault is open, without taking the workspace guard.
    pub fn is_unlocked(&self) -> bool {
        self.session.is_unlocked()
    }

    /// Start the connector poll loop after an unlock. A no-op if it is already
    /// running, the Python connector is not installed, or the Experimental
    /// connectors switch is off.
    pub fn start_background(&self, app: tauri::AppHandle) {
        // A loop from the previous unlock may still be finishing its last
        // poll; resuming lets it continue instead of starting a second one.
        self.connectors.resume_all();
        // Nothing below may run a connector before the switch is on.
        if !self.connectors.is_enabled() {
            return;
        }
        // Every unlock hands the connector the password from Keys, or none when
        // the entry was deleted, so nothing is asked for again until a lock.
        self.load_vklass_secrets();
        if self.connectors.vklass.available() {
            self.start_schedule_loop(app.clone());
            self.start_mail_loop(app.clone());
        }
        self.start_gmail_loop(app.clone());
        // Reminders run for every source's events, not only the school's.
        self.start_reminders_loop(app);
    }

    /// Hand the connector the saved Vklass sign-in from Keys, or none when the
    /// entry is gone or incomplete. Runs on the already-unlocked session.
    fn load_vklass_secrets(&self) {
        let secrets = self.session.with(|ws| {
            let key = vklass_key(ws)?;
            let username = key.username.clone().unwrap_or_default();
            let password = ws.key_secret(key.id).ok()?.expose().to_owned();
            if username.is_empty() || password.is_empty() {
                return None;
            }
            Some((username, password))
        });
        self.connectors.vklass.set_secrets(secrets.flatten());
    }

    fn start_schedule_loop(&self, app: tauri::AppHandle) {
        if self.scheduler.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let interval = poll_interval();
            let mut first = true;
            loop {
                {
                    let state = app.state::<AppState>();
                    // A lock or the switch being turned off ends the loop; the
                    // switch turning on again starts it anew.
                    if !state.session.is_unlocked() || !state.connectors.is_enabled() {
                        break;
                    }
                    if !first && !wait_while_unlocked(&state, interval) {
                        break;
                    }
                }
                first = false;
                let state = app.state::<AppState>();
                // A failed poll is recorded on the source and retried next time.
                let _ = state.sync_schedule_now(&app);
            }
            let state = app.state::<AppState>();
            state.connectors.vklass.stop();
            state.scheduler.store(false, Ordering::SeqCst);
        });
    }

    fn start_mail_loop(&self, app: tauri::AppHandle) {
        if self.mail_scheduler.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let interval = inbox_poll_interval();
            let mut first = true;
            loop {
                {
                    let state = app.state::<AppState>();
                    // A lock or the switch being turned off ends the loop; the
                    // switch turning on again starts it anew.
                    if !state.session.is_unlocked() || !state.connectors.is_enabled() {
                        break;
                    }
                    if !first && !wait_while_unlocked(&state, interval) {
                        break;
                    }
                }
                first = false;
                let state = app.state::<AppState>();
                let _ = state.sync_mail_now(&app);
            }
            let state = app.state::<AppState>();
            state.connectors.vklass.stop();
            state.mail_scheduler.store(false, Ordering::SeqCst);
        });
    }

    fn start_gmail_loop(&self, app: tauri::AppHandle) {
        if !self.connectors.google.available() {
            return;
        }
        if self.gmail_scheduler.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let interval = gmail_poll_interval();
            let mut first = true;
            loop {
                {
                    let state = app.state::<AppState>();
                    // A lock or the switch being turned off ends the loop; the
                    // switch turning on again starts it anew.
                    if !state.session.is_unlocked() || !state.connectors.is_enabled() {
                        break;
                    }
                    if !first && !wait_while_unlocked(&state, jitter(interval)) {
                        break;
                    }
                }
                first = false;
                let state = app.state::<AppState>();
                // A failed poll is recorded on the source and retried next time;
                // overlapping polls are coalesced inside the Gmail sync.
                let _ = state.sync_gmail_inbox(&app, false);
            }
            let state = app.state::<AppState>();
            state.connectors.google.stop();
            state.gmail_scheduler.store(false, Ordering::SeqCst);
        });
    }

    /// Reminders need minute precision, so the cadence is fixed; a lock ends
    /// the loop and the next unlock starts it again with a fresh first tick,
    /// which also re-reads the horizon after the vault was closed.
    fn start_reminders_loop(&self, app: tauri::AppHandle) {
        if self.reminders_scheduler.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let interval = REMINDER_TICK;
            let mut first = true;
            loop {
                {
                    let state = app.state::<AppState>();
                    // A lock ends the loop; nothing fires while locked.
                    if !state.session.is_unlocked() {
                        break;
                    }
                    if !first && !wait_while_unlocked_reminders(&state, interval) {
                        break;
                    }
                }
                first = false;
                let state = app.state::<AppState>();
                // Only the first tick after an unlock shows the "while you
                // were away" summary; later ticks only raise reminders.
                state.tick_reminders(&app, first);
            }
            app.state::<AppState>()
                .reminders_scheduler
                .store(false, Ordering::SeqCst);
        });
    }

    /// One reminder pass: read the horizon, raise what is due and record it.
    /// `include_summary` is true only on the first tick after an unlock, when
    /// the "while you were away" summary belongs. Every error is swallowed;
    /// the next tick simply tries again.
    fn tick_reminders(&self, app: &tauri::AppHandle, include_summary: bool) {
        let outcome = self.with_workspace(|ws| {
            let (from, to) = domain::reminders::horizon(domain::local_date_today(now_ms()));
            let events = ws.list_events_visible(&from.to_string(), &to.to_string())?;
            let reminder_events = domain::reminders::reminder_events(&events, now_ms());
            let fired = ws.fired_reminders()?;
            let due = domain::reminders::due_reminders(&reminder_events, &fired);
            for reminder in &due {
                ws.mark_reminder_fired(&reminder.key())?;
            }
            // Pruning is housekeeping; a failed prune still fires.
            let _ = ws.prune_reminders();
            let summary = if include_summary {
                self.take_change_summary(ws)?
            } else {
                None
            };
            Ok((due, summary))
        });
        let (due, summary) = match outcome {
            Ok((due, summary)) => (due, summary),
            // A locked or failed workspace is normal at a lock boundary.
            Err(_) => return,
        };
        for reminder in due {
            let _ = app.emit(
                "reminder://due",
                serde_json::json!({
                    "title": reminder.title,
                    "kind": reminder.kind,
                }),
            );
        }
        if let Some(summary) = summary {
            let _ = app.emit(
                "reminder://due",
                serde_json::json!({
                    "title": summary,
                    "kind": "changes",
                }),
            );
        }
    }

    /// The one on-start summary of what changed while Horus was closed, and
    /// the mark that says it has been shown. Reads the schedule changes
    /// detected after the mark was last written, so the summary fires once
    /// per launch and never repeats old rows.
    fn take_change_summary(&self, ws: &mut Workspace) -> horus_core::Result<Option<String>> {
        let since: Option<i64> = ws
            .setting(REMINDER_LAST_SUMMARY)?
            .and_then(|value| value.parse().ok());
        let changes = ws.list_event_changes_since(since.unwrap_or(0), SUMMARY_MAX_CHANGES)?;
        if changes.is_empty() {
            return Ok(None);
        }
        let line = match changes.len() {
            1 => domain::change_summary_line(&changes[0]),
            _ => format!("{} schedule updates", changes.len()),
        };
        // The mark moves only when a summary was actually shown, so rows
        // detected after a failed emit stay pending.
        ws.set_setting(REMINDER_LAST_SUMMARY, &now_ms().to_string())?;
        Ok(Some(format!("While you were away: {line}")))
    }

    /// One schedule sync: read the connector outside the vault lock, then
    /// write the result in a short transaction.
    pub fn sync_schedule_now(&self, app: &tauri::AppHandle) -> IpcResult<SyncDto> {
        if !self.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        if !self.connectors.vklass.available() {
            return Err(IpcError::new(
                ErrorCode::Unavailable,
                "The Vklass connector isn't installed for this build.",
            ));
        }
        let (from, to) = domain::schedule_window(7, schedule_days_ahead());
        self.with_workspace(|ws| {
            ws.ensure_source(VKLASS_SOURCE_ID, "vklass", "Vklass")?;
            Ok(())
        })?;
        let status = match self.connectors.vklass.status() {
            Ok(status) => status,
            Err(err) => {
                let message = err.to_string();
                let _ = self
                    .with_workspace(|ws| ws.record_sync(VKLASS_SOURCE_ID, false, Some(&message)));
                emit_organizer_changed(app);
                return Err(err.into());
            }
        };
        if !status.configured && !status.has_session {
            let message = "Sign in to Vklass to sync the schedule.";
            self.with_workspace(|ws| {
                ws.set_source_status(VKLASS_SOURCE_ID, STATUS_NEEDS_AUTH, Some(message))
            })?;
            emit_organizer_changed(app);
            return Err(IpcError::new(ErrorCode::Unavailable, message));
        }
        self.with_workspace(|ws| ws.set_source_status(VKLASS_SOURCE_ID, STATUS_SYNCING, None))?;
        emit_organizer_changed(app);

        let output = match self.connectors.vklass.list_events(&from, &to) {
            Ok(output) => output,
            Err(err) => {
                let message = err.to_string();
                let _ = self
                    .with_workspace(|ws| ws.record_sync(VKLASS_SOURCE_ID, false, Some(&message)));
                emit_organizer_changed(app);
                return Err(err.into());
            }
        };
        let count = self.with_workspace(|ws| {
            // An empty feed stores nothing: no comparison and no upsert, so
            // the last good data survives a half-working connector.
            if output.events.is_empty() {
                ws.record_sync(VKLASS_SOURCE_ID, true, None)?;
                return Ok(0);
            }
            ws.detect_event_changes(VKLASS_SOURCE_ID, &output.events, &output.covered)?;
            let count = ws.upsert_events(VKLASS_SOURCE_ID, &output.events, &output.covered)?;
            ws.record_sync(VKLASS_SOURCE_ID, true, None)?;
            Ok(count)
        })?;
        emit_organizer_changed(app);
        Ok(SyncDto {
            events: count as f64,
            covered_from: output.covered.from,
            covered_to: output.covered.to,
            synced_at: now_ms() as f64,
        })
    }

    /// Manual or scheduled entry point for one source.
    pub fn sync_mail_source(
        &self,
        app: &tauri::AppHandle,
        source_id: &str,
    ) -> IpcResult<MailSyncDto> {
        match source_id {
            VKLASS_SOURCE_ID => self.sync_vklass_mail(app),
            "gmail" => self.sync_gmail_inbox(app, true),
            other => Err(IpcError::new(
                ErrorCode::InvalidInput,
                format!("{other} is not a schedulable inbox source"),
            )),
        }
    }

    /// Kept for the existing Vklass loop and old callers.
    pub fn sync_mail_now(&self, app: &tauri::AppHandle) -> IpcResult<MailSyncDto> {
        self.sync_mail_source(app, VKLASS_SOURCE_ID)
    }

    /// One Gmail sync: at most one at a time. A background poll that finds one
    /// in flight is dropped; a manual call reports busy.
    pub fn sync_gmail_inbox(
        &self,
        app: &tauri::AppHandle,
        refresh: bool,
    ) -> IpcResult<MailSyncDto> {
        if self.gmail_inflight.swap(true, Ordering::SeqCst) {
            return Err(IpcError::new(
                ErrorCode::Busy,
                "a Gmail sync is already running",
            ));
        }
        let result = self.sync_gmail_inbox_inner(app, refresh);
        self.gmail_inflight.store(false, Ordering::SeqCst);
        result
    }

    fn sync_gmail_inbox_inner(
        &self,
        app: &tauri::AppHandle,
        refresh: bool,
    ) -> IpcResult<MailSyncDto> {
        if !self.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let spec = SourceSpec::get("gmail").ok_or_else(|| {
            IpcError::new(ErrorCode::Internal, "the Gmail source is not registered")
        })?;
        let host = self.connectors.for_source(spec.id).ok_or_else(|| {
            IpcError::new(
                ErrorCode::Unavailable,
                format!("the {} connector isn't registered", spec.display_name),
            )
        })?;
        if !host.available() {
            return Err(IpcError::new(
                ErrorCode::Unavailable,
                "The Google connector isn't installed for this build.",
            ));
        }
        self.with_workspace(|ws| {
            ws.ensure_source(spec.id, spec.connector_id, spec.display_name)?;
            Ok(())
        })?;
        let status = match host.status() {
            Ok(status) => status,
            Err(err) => {
                let message = err.to_string();
                let _ =
                    self.with_workspace(|ws| ws.record_mail_sync(spec.id, false, Some(&message)));
                emit_mail_changed(app);
                return Err(err.into());
            }
        };
        if !status.has_session {
            let message = "Sign in with Google to sync Gmail.";
            self.with_workspace(|ws| {
                ws.set_mail_status(spec.id, STATUS_NEEDS_AUTH, Some(message))
            })?;
            emit_mail_changed(app);
            return Err(IpcError::new(ErrorCode::Unavailable, message));
        }
        self.with_workspace(|ws| ws.set_mail_status(spec.id, STATUS_SYNCING, None))?;
        emit_mail_changed(app);

        let since = mail_since(30);
        let output =
            match host.list_messages_refresh(&since, None, if refresh { Some(true) } else { None })
            {
                Ok(output) => output,
                Err(err) => {
                    let message = err.to_string();
                    let _ = self
                        .with_workspace(|ws| ws.record_mail_sync(spec.id, false, Some(&message)));
                    emit_mail_changed(app);
                    return Err(err.into());
                }
            };

        let (baseline, activity, message_count) = self.with_workspace(|ws| {
            let status = ws.mail_status(spec.id)?;
            let activity = ws.message_activity(spec.id, &output.messages)?;
            let count = ws.upsert_messages(spec.id, &output.messages)?;
            ws.record_mail_sync(spec.id, true, None)?;
            Ok((status.last_ok_at.is_none(), activity, count))
        })?;
        emit_mail_changed(app);
        let fresh = activity.new_unread + activity.updated_unread;
        if !baseline && fresh > 0 {
            emit_mail_new(app, spec.id, fresh);
        }
        Ok(MailSyncDto {
            notifications: 0.0,
            messages: message_count as f64,
            synced_at: now_ms() as f64,
        })
    }

    /// One Vklass inbox sync: notifications plus every message page the
    /// connector offers, then a short write transaction.
    fn sync_vklass_mail(&self, app: &tauri::AppHandle) -> IpcResult<MailSyncDto> {
        if !self.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        if !self.connectors.vklass.available() {
            return Err(IpcError::new(
                ErrorCode::Unavailable,
                "The Vklass connector isn't installed for this build.",
            ));
        }
        self.with_workspace(|ws| {
            ws.ensure_source(VKLASS_SOURCE_ID, "vklass", "Vklass")?;
            Ok(())
        })?;
        let status = match self.connectors.vklass.status() {
            Ok(status) => status,
            Err(err) => {
                let message = err.to_string();
                let _ = self.with_workspace(|ws| {
                    ws.record_mail_sync(VKLASS_SOURCE_ID, false, Some(&message))
                });
                emit_mail_changed(app);
                return Err(err.into());
            }
        };
        if !status.configured && !status.has_session {
            let message = "Sign in to Vklass to sync notifications and messages.";
            self.with_workspace(|ws| {
                ws.set_mail_status(VKLASS_SOURCE_ID, STATUS_NEEDS_AUTH, Some(message))
            })?;
            emit_mail_changed(app);
            return Err(IpcError::new(ErrorCode::Unavailable, message));
        }
        self.with_workspace(|ws| ws.set_mail_status(VKLASS_SOURCE_ID, STATUS_SYNCING, None))?;
        emit_mail_changed(app);

        let since = mail_since(30);
        let notifications = match self.connectors.vklass.list_notifications(&since) {
            Ok(output) => output,
            Err(err) => {
                let message = err.to_string();
                let _ = self.with_workspace(|ws| {
                    ws.record_mail_sync(VKLASS_SOURCE_ID, false, Some(&message))
                });
                emit_mail_changed(app);
                return Err(err.into());
            }
        };
        let notification_count = self.with_workspace(|ws| {
            ws.upsert_notifications(VKLASS_SOURCE_ID, &notifications.notifications)
        })?;
        let mut messages = Vec::new();
        let mut cursor = None;
        for _ in 0..10 {
            let page = match self
                .connectors
                .vklass
                .list_messages(&since, cursor.as_deref())
            {
                Ok(page) => page,
                Err(err) => {
                    let message = err.to_string();
                    let _ = self.with_workspace(|ws| {
                        ws.record_mail_sync(VKLASS_SOURCE_ID, false, Some(&message))
                    });
                    emit_mail_changed(app);
                    return Err(err.into());
                }
            };
            messages.extend(page.messages);
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        let message_count = self.with_workspace(|ws| {
            let message_count = ws.upsert_messages(VKLASS_SOURCE_ID, &messages)?;
            ws.record_mail_sync(VKLASS_SOURCE_ID, true, None)?;
            Ok(message_count)
        })?;
        emit_mail_changed(app);
        Ok(MailSyncDto {
            notifications: notification_count as f64,
            messages: message_count as f64,
            synced_at: now_ms() as f64,
        })
    }

    /// Run `f` against the unlocked workspace, or fail with `Locked`.
    pub(crate) fn with_workspace<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        match self.session.with(f) {
            Some(result) => Ok(result?),
            None => Err(IpcError::locked()),
        }
    }

    /// Add folders dropped onto the window as projects. Returns how many
    /// were added, or `None` while locked. Paths come from the operating
    /// system's drop event, never from the webview.
    pub fn add_dropped_folders(&self, paths: &[PathBuf]) -> Option<usize> {
        if !self.session.is_unlocked() {
            return None;
        }
        let mut projects = self.projects();
        Some(
            paths
                .iter()
                .filter(|path| path.is_dir())
                .filter(|path| projects.add_project(path).is_ok())
                .count(),
        )
    }

    /// Read a picture dropped onto the window into a data URL, returning its
    /// file name too. `None` while locked, or when the file is not one of the
    /// supported pictures or is larger than 1.5 MB. Rust does the reading, so
    /// the webview never receives a path.
    pub fn dropped_image(&self, path: &std::path::Path) -> Option<(String, String)> {
        if !self.session.is_unlocked() {
            return None;
        }
        // Check the size before reading, and judge the type by its bytes: a
        // renamed file is not trusted, and a huge one is never loaded.
        let size = std::fs::metadata(path).ok()?.len();
        if size > MAX_DROPPED_IMAGE_BYTES as u64 {
            return None;
        }
        let mut file = std::fs::File::open(path).ok()?;
        let mut head = [0u8; 12];
        let read = file.read(&mut head).ok()?;
        let mime = domain::image_mime(&head[..read])?;
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() > MAX_DROPPED_IMAGE_BYTES {
            return None;
        }
        let name = path.file_name()?.to_str()?.to_owned();
        Some((name, format!("data:{mime};base64,{}", B64.encode(&bytes))))
    }

    /// Shared by create and unlock: serialised, and cancelled by `lock`.
    async fn open_session(
        &self,
        already_unlocked: impl FnOnce() -> IpcResult<()>,
        open: impl FnOnce(PathBuf) -> horus_core::Result<Workspace> + Send + 'static,
    ) -> IpcResult<()> {
        let ticket = match self.session.begin() {
            Err(Busy) => {
                return Err(IpcError::new(
                    ErrorCode::Busy,
                    "another unlock is in progress",
                ))
            }
            Ok((Begin::AlreadyUnlocked, _)) => return already_unlocked(),
            Ok((Begin::Started, Some(ticket))) => ticket,
            Ok((Begin::Started, None)) => return Err(IpcError::internal()),
        };
        let dir = self.data_dir.clone();
        // Argon2 is deliberately slow: keep it off the async worker threads.
        let joined = tauri::async_runtime::spawn_blocking(move || open(dir)).await;
        let (workspace, error) = match joined {
            Ok(Ok(ws)) => (Some(ws), None),
            Ok(Err(e)) => (None, Some(IpcError::from(e))),
            Err(_) => (None, Some(IpcError::internal())),
        };
        let had_workspace = workspace.is_some();
        let stored = self.session.finish(ticket, workspace);
        match (stored, error) {
            (true, _) => Ok(()),
            (false, Some(e)) => Err(e),
            // Opened fine but a lock arrived meanwhile: the lock wins.
            (false, None) if had_workspace => Err(IpcError::locked()),
            (false, None) => Err(IpcError::internal()),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VaultStatus {
    NoVault,
    Locked,
    Unlocked,
}

#[derive(Debug, Serialize, Type)]
pub struct PageDto {
    pub id: String,
    pub title: String,
    /// Unix milliseconds.
    pub created_at: f64,
    /// Unix milliseconds.
    pub updated_at: f64,
    pub pinned: bool,
    pub project_id: Option<String>,
    /// Unix milliseconds; set while the page is in the trash.
    pub deleted_at: Option<f64>,
    /// The page this one sits inside, if any.
    pub parent_id: Option<String>,
    /// Whether this page itself carries the Private mark.
    pub private: bool,
    /// An emoji, or `icon:<name>` for one of the app's icons.
    pub icon: Option<String>,
    /// Fractional index among the page's siblings.
    pub position: String,
    /// Set when the page is an entry of a collection.
    pub collection_id: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct SearchHitDto {
    pub page: PageDto,
    /// Text around the match. Matched words sit between U+0002 and U+0003.
    pub snippet: String,
}

#[derive(Debug, Serialize, Type)]
pub struct PageLinkDto {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Serialize, Type)]
pub struct PageTagDto {
    pub page_id: String,
    pub tag: String,
}

#[derive(Debug, Serialize, Type)]
pub struct PageGraphDto {
    pub links: Vec<PageLinkDto>,
    pub tags: Vec<PageTagDto>,
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    /// The folder on this device, if one is linked.
    pub path: Option<String>,
    /// Whether that folder exists right now.
    pub available: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct FileEntryDto {
    pub name: String,
    /// Relative to the project folder, `/` separated.
    pub rel_path: String,
    pub is_dir: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectFileDto {
    /// Relative to the project folder, `/` separated.
    pub path: String,
    pub size: f64,
    /// Unix milliseconds.
    pub modified_at: Option<f64>,
}

impl From<domain::FileInfo> for ProjectFileDto {
    fn from(f: domain::FileInfo) -> Self {
        Self {
            path: f.path,
            size: f.size as f64,
            modified_at: f.modified_at.map(|ms| ms as f64),
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct TextPreviewDto {
    /// At most 256 KB, as UTF-8 (invalid bytes replaced).
    pub text: String,
    /// True when the file was longer than what is returned.
    pub truncated: bool,
    /// True for a binary file; `text` is then empty.
    pub binary: bool,
    /// Full size of the file in bytes.
    pub size: f64,
}

impl From<domain::TextPreview> for TextPreviewDto {
    fn from(p: domain::TextPreview) -> Self {
        Self {
            text: p.text,
            truncated: p.truncated,
            binary: p.binary,
            size: p.size as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct SourceDto {
    pub id: String,
    pub name: String,
    pub status: String,
    pub status_message: Option<String>,
    /// Unix milliseconds.
    pub last_sync_at: Option<f64>,
    /// Unix milliseconds.
    pub last_ok_at: Option<f64>,
    /// While true, nothing from this source reaches a paired app.
    pub hidden_from_apps: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct EventDto {
    pub id: String,
    pub title: String,
    pub all_day: bool,
    /// RFC 3339 for timed events, `YYYY-MM-DD` for all-day events.
    pub start: String,
    pub end: Option<String>,
    pub start_date: String,
    pub kind: String,
    pub cancelled: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct ConnectorStatusDto {
    pub available: bool,
    pub configured: bool,
    pub has_session: bool,
    pub running: bool,
    pub message: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct ConnectorInfoDto {
    pub id: String,
    pub name: String,
    pub available: bool,
}

#[derive(Debug, Serialize, Deserialize, Type)]
pub struct SignInStatusDto {
    pub state: String,
    pub gmail: bool,
    pub classroom: bool,
    pub message: Option<String>,
}

/// One row of the "What changed" list: what happened, to which event, and
/// the values it moved from and to. `from`/`to` also carry the added and
/// removed counts of a `bulk` re-import notice.
#[derive(Debug, Serialize, Type)]
pub struct ChangeDto {
    pub kind: String,
    pub external_id: Option<String>,
    pub title: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Unix milliseconds.
    pub detected_at: Option<f64>,
}

impl From<ScheduleChange> for ChangeDto {
    fn from(change: ScheduleChange) -> Self {
        Self {
            kind: change.kind,
            external_id: change.external_id,
            title: change.title,
            from: change.from,
            to: change.to,
            detected_at: None,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct SyncDto {
    pub events: f64,
    pub covered_from: String,
    pub covered_to: String,
    /// Unix milliseconds.
    pub synced_at: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct MailStatusDto {
    pub status: String,
    pub status_message: Option<String>,
    /// Unix milliseconds.
    pub last_sync_at: Option<f64>,
    /// Unix milliseconds.
    pub last_ok_at: Option<f64>,
    pub unread_notifications: f64,
    pub unread_messages: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct NotificationDto {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub title: String,
    pub body: Option<String>,
    pub url: Option<String>,
    pub posted_at: String,
    pub seen: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct MessageDto {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub thread_id: String,
    pub sender: Option<String>,
    pub subject: Option<String>,
    pub body: Option<String>,
    pub sent_at: String,
    pub url: Option<String>,
    pub unread: bool,
    pub has_attachments: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct MailSyncDto {
    pub notifications: f64,
    pub messages: f64,
    /// Unix milliseconds.
    pub synced_at: f64,
}

impl From<SourceSummary> for SourceDto {
    fn from(source: SourceSummary) -> Self {
        Self {
            id: source.id,
            name: source.name,
            status: source.status,
            status_message: source.status_message,
            last_sync_at: source.last_sync_at.map(|t| t as f64),
            last_ok_at: source.last_ok_at.map(|t| t as f64),
            hidden_from_apps: source.hidden_from_apps,
        }
    }
}

impl From<MailStatus> for MailStatusDto {
    fn from(status: MailStatus) -> Self {
        Self {
            status: status.status,
            status_message: status.status_message,
            last_sync_at: status.last_sync_at.map(|t| t as f64),
            last_ok_at: status.last_ok_at.map(|t| t as f64),
            unread_notifications: status.unread_notifications as f64,
            unread_messages: status.unread_messages as f64,
        }
    }
}

impl From<MailNotification> for NotificationDto {
    fn from(notification: MailNotification) -> Self {
        Self {
            id: notification.id,
            source_id: notification.source_id,
            source_name: notification.source_name,
            title: notification.title,
            body: notification.body,
            url: notification.url,
            posted_at: notification.posted_at,
            seen: notification.seen,
        }
    }
}

impl From<MailMessage> for MessageDto {
    fn from(message: MailMessage) -> Self {
        Self {
            id: message.id,
            source_id: message.source_id,
            source_name: message.source_name,
            thread_id: message.thread_id,
            sender: message.sender,
            subject: message.subject,
            body: message.body,
            sent_at: message.sent_at,
            url: message.url,
            unread: message.unread,
            has_attachments: message.has_attachments,
        }
    }
}

impl From<OrganizerEvent> for EventDto {
    fn from(event: OrganizerEvent) -> Self {
        Self {
            id: event.id,
            title: event.title,
            all_day: event.all_day,
            start: event.start,
            end: event.end,
            start_date: event.start_date,
            kind: event.kind,
            cancelled: event.cancelled,
            location: event.location,
            description: event.description,
            url: event.url,
        }
    }
}

/// One event from every source the vault shares, as the merged calendar
/// shows it: the source's display name instead of an id, and no url —
/// the same rule the door's calendar tool follows.
#[derive(Debug, Serialize, Type)]
pub struct VisibleEventDto {
    pub id: String,
    pub title: String,
    pub all_day: bool,
    /// RFC 3339 for timed events, `YYYY-MM-DD` for all-day events.
    pub start: String,
    pub end: Option<String>,
    /// The day the event starts on, `YYYY-MM-DD`.
    pub start_date: String,
    pub kind: String,
    pub cancelled: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub source: String,
}

impl From<domain::VisibleEvent> for VisibleEventDto {
    fn from(event: domain::VisibleEvent) -> Self {
        let start_date = event.start[..10].to_owned();
        let start = event.start.clone();
        Self {
            id: event.id,
            title: event.title,
            all_day: event.all_day,
            start,
            end: event.end,
            start_date,
            kind: event.kind,
            cancelled: event.cancelled,
            location: event.location,
            description: event.description,
            source: event.source,
        }
    }
}

impl ConnectorStatusDto {
    fn from_status(status: ConnectorStatus, available: bool) -> Self {
        Self {
            available,
            configured: status.configured,
            has_session: status.has_session,
            running: available,
            message: status.message,
        }
    }
}

impl From<ProjectSummary> for ProjectDto {
    fn from(p: ProjectSummary) -> Self {
        Self {
            id: p.id.to_string(),
            name: p.name,
            path: p.path,
            available: p.available,
        }
    }
}

impl From<FileEntry> for FileEntryDto {
    fn from(e: FileEntry) -> Self {
        Self {
            name: e.name,
            rel_path: e.rel_path,
            is_dir: e.is_dir,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct PageStateDto {
    pub page: PageDto,
    /// Full Yjs state, base64 (standard alphabet).
    pub state: String,
}

impl From<PageSummary> for PageDto {
    fn from(p: PageSummary) -> Self {
        Self {
            id: p.id.to_string(),
            title: p.title,
            // Millisecond timestamps are far below 2^53, so this is exact.
            created_at: p.created_at as f64,
            updated_at: p.updated_at as f64,
            pinned: p.pinned,
            project_id: p.project_id.map(|id| id.to_string()),
            deleted_at: p.deleted_at.map(|ms| ms as f64),
            parent_id: p.parent_id.map(|id| id.to_string()),
            private: p.private,
            icon: p.icon,
            position: p.position,
            collection_id: p.collection_id.map(|id| id.to_string()),
        }
    }
}

impl From<PageState> for PageStateDto {
    fn from(s: PageState) -> Self {
        Self {
            page: s.page.into(),
            state: B64.encode(s.state),
        }
    }
}

fn parse_page_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid page id"))
}

fn parse_project_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid project id"))
}

impl AppState {
    /// Run `f` on one page. Lock status is checked before the input is looked at.
    fn with_page<T>(
        &self,
        page_id: &str,
        f: impl FnOnce(&mut Workspace, Uuid) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        self.with_workspace(|_| Ok(()))?;
        let id = parse_page_id(page_id)?;
        self.with_workspace(|ws| f(ws, id))
    }
}

fn vault_status_of(state: &AppState) -> IpcResult<VaultStatus> {
    if state.session.is_unlocked() {
        Ok(VaultStatus::Unlocked)
    } else if vault::exists(&state.data_dir) {
        Ok(VaultStatus::Locked)
    } else {
        Ok(VaultStatus::NoVault)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn vault_status(state: State<'_, AppState>) -> IpcResult<VaultStatus> {
    vault_status_of(&state)
}

/// Create the vault and leave it unlocked. Returns the recovery key, which
/// is shown to the user once and stored nowhere.
#[tauri::command]
#[specta::specta]
pub async fn vault_create(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    passphrase: String,
) -> IpcResult<String> {
    let passphrase = SecretString::from(passphrase);
    state
        .open_session(
            || Err(horus_core::Error::VaultExists.into()),
            move |dir| Workspace::create(&dir, &passphrase),
        )
        .await?;
    let key = state
        .with_workspace(|ws| Ok(ws.take_recovery_key()))?
        .ok_or_else(IpcError::internal)?;
    // A fresh vault has no paired apps, so this is a no-op today; it keeps the
    // door's state correct if creation ever carries apps over.
    state.sync_door_transports();
    // The vault is open: start the idle clock and read the default choices.
    state.hardening_on_unlocked();
    state.start_background(app);
    Ok(key.to_text().to_string())
}

/// Forgotten passphrase: open the vault with the recovery key and set a new
/// passphrase. Leaves the vault unlocked.
#[tauri::command]
#[specta::specta]
pub async fn vault_recover(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    recovery_key: String,
    new_passphrase: String,
) -> IpcResult<()> {
    let recovery_key = SecretString::from(recovery_key);
    let new_passphrase = SecretString::from(new_passphrase);
    state
        .open_session(
            || {
                Err(IpcError::new(
                    ErrorCode::InvalidInput,
                    "the vault is already unlocked",
                ))
            },
            move |dir| {
                let key = RecoveryKey::parse(recovery_key.expose_secret())?;
                Workspace::open(vault::recover(&dir, &key, &new_passphrase)?)
            },
        )
        .await?;
    // Recovering also unlocks: finish the one-time projects move here too.
    state.prepare_projects_after_unlock()?;
    state.sync_door_transports();
    state.hardening_on_unlocked();
    state.start_background(app);
    Ok(())
}

/// Run a slow vault-file operation (Argon2) off the async threads. Only
/// allowed while unlocked: the person at the keyboard already opened the vault.
async fn with_vault_files<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(PathBuf) -> horus_core::Result<T> + Send + 'static,
) -> IpcResult<T> {
    state.with_workspace(|_| Ok(()))?;
    let dir = state.data_dir.clone();
    match tauri::async_runtime::spawn_blocking(move || work(dir)).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(IpcError::internal()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn vault_change_passphrase(
    state: State<'_, AppState>,
    current: String,
    next: String,
) -> IpcResult<()> {
    let current = SecretString::from(current);
    let next = SecretString::from(next);
    with_vault_files(&state, move |dir| {
        vault::change_passphrase(&dir, &current, &next)
    })
    .await
}

/// Issue a new recovery key (the old one stops working). Asks for the
/// passphrase again, so an unattended unlocked app cannot be used to mint one.
#[tauri::command]
#[specta::specta]
pub async fn vault_new_recovery_key(
    state: State<'_, AppState>,
    passphrase: String,
) -> IpcResult<String> {
    let passphrase = SecretString::from(passphrase);
    with_vault_files(&state, move |dir| {
        Ok(vault::new_recovery_key(&dir, &passphrase)?
            .to_text()
            .to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn vault_has_recovery_key(state: State<'_, AppState>) -> IpcResult<bool> {
    Ok(vault::has_recovery_key(&state.data_dir)?)
}

#[derive(Debug, Serialize, Type)]
pub struct BackupDto {
    pub name: String,
    /// Unix milliseconds.
    pub created_at: f64,
    pub size_bytes: f64,
    /// `local` (the data folder) or `second` (the chosen folder).
    pub source: String,
}

fn backup_dto(backup: BackupInfo, source: &str) -> BackupDto {
    BackupDto {
        name: backup.name,
        created_at: backup.created_at as f64,
        size_bytes: backup.size_bytes as f64,
        source: source.to_owned(),
    }
}

/// Backups in both locations, newest first. Works while locked, so a backup
/// can be restored from the unlock screen; it reveals only dates and sizes.
#[tauri::command]
#[specta::specta]
pub async fn backup_list(state: State<'_, AppState>) -> IpcResult<Vec<BackupDto>> {
    let second = state.hardening_settings().second_folder;
    Ok(
        domain::list_backups_everywhere(&state.data_dir, second.as_deref())?
            .into_iter()
            .map(|entry| {
                let source = match entry.location {
                    domain::BackupLocation::Local => "local",
                    domain::BackupLocation::Second => "second",
                };
                backup_dto(entry.backup, source)
            })
            .collect(),
    )
}

#[tauri::command]
#[specta::specta]
pub async fn backup_now(app: tauri::AppHandle, state: State<'_, AppState>) -> IpcResult<BackupDto> {
    let dir = state.data_dir.clone();
    let backup = state.with_workspace(|ws| ws.backup(&dir))?;
    // Copy it to the second folder and start its check; a failure there never
    // fails the backup that just succeeded.
    crate::hardening::reconcile_backup(
        &app,
        backup.clone(),
        state.hardening_settings().second_folder,
    );
    Ok(backup_dto(backup, "local"))
}

/// Replace the vault with a backup. Only while locked; the files replaced are
/// kept in `backups/replaced-<time>/`.
#[tauri::command]
#[specta::specta]
pub async fn backup_restore(
    state: State<'_, AppState>,
    name: String,
    source: String,
) -> IpcResult<()> {
    // Holding the unlock slot keeps an unlock from opening the database
    // while its files are being swapped.
    let ticket = match state.session.begin() {
        Ok((Begin::Started, Some(ticket))) => ticket,
        Ok((Begin::AlreadyUnlocked, _)) => {
            return Err(IpcError::new(
                ErrorCode::InvalidInput,
                "lock the vault before restoring a backup",
            ))
        }
        _ => return Err(IpcError::new(ErrorCode::Busy, "an unlock is in progress")),
    };
    if source != "local" && source != "second" {
        state.session.finish(ticket, None);
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "that is not a backup location",
        ));
    }
    let dir = state.data_dir.clone();
    // The copy the person chose is the one that gets used. A second-folder
    // backup is copied into the data folder first, replacing a local copy of
    // the same name, so the restore itself always runs on local files.
    let second = state.hardening_settings().second_folder;
    let result = tauri::async_runtime::spawn_blocking(move || {
        if source == "second" {
            let second = second
                .as_deref()
                .ok_or(horus_core::Error::BackupNotFound(name.clone()))?;
            domain::copy_backup_from_second(second, &dir, &name)?;
            domain::restore_backup(&dir, &name)
        } else {
            domain::restore_backup_from(&dir, second.as_deref(), &name)
        }
    })
    .await;
    state.session.finish(ticket, None);
    match result {
        Ok(restored) => restored?,
        Err(_) => return Err(IpcError::internal()),
    }
    // The restored vault came with its own projects.db: reopen it so no
    // connection keeps writing to the old file.
    state.reopen_projects()?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn vault_unlock(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    passphrase: String,
) -> IpcResult<()> {
    let passphrase = SecretString::from(passphrase);
    state
        .open_session(
            || Ok(()),
            move |dir| {
                let workspace = Workspace::open(vault::unlock(&dir, &passphrase)?)?;
                // A failed backup must never keep the owner out of the vault.
                let _ = workspace.backup_if_due(&dir);
                Ok(workspace)
            },
        )
        .await?;
    // Move projects out of the vault the first time, and mirror the apps that
    // may use Projects so the door can answer while locked.
    state.prepare_projects_after_unlock()?;
    // Catch the index up in the background, so the first search is fast.
    let index_app = app.clone();
    std::thread::spawn(move || index_stale_pages(&index_app));
    // Extract document text next to the page index, one document at a time,
    // decrypting under the lock and parsing outside it.
    crate::document_commands::start_text_catch_up(&app);
    // The door runs while Horus runs and at least one app is paired.
    state.sync_door_transports();
    // Read the auto-lock and backup choices, start the idle clock, and catch up
    // the newest backup (copy to the second folder, resume its check).
    state.hardening_on_unlocked();
    crate::hardening::after_unlock(&app);
    state.start_background(app);
    Ok(())
}

/// The one lock path. The owner's Lock button, the idle timer, a sleep event
/// and a screen lock all end here, so no trigger can miss a piece of the
/// teardown.
pub async fn lock_vault(app: &tauri::AppHandle) -> IpcResult<()> {
    // A CSV preview holds file text in memory; it must not outlive the lock.
    crate::collection_commands::clear_csv_cache();
    // A secret copied from Keys is another decrypted value: take it back before
    // the vault closes. Reading the clipboard can block, so it runs off the
    // async worker threads.
    let handle = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let clipboard = crate::keys_commands::SystemClipboard::new(handle.clone());
        state.clipboard_guard().clear_at_lock(&clipboard);
    })
    .await;
    let state = app.state::<AppState>();
    state.lock_local_state();
    Ok(())
}

impl AppState {
    /// Everything in the lock teardown that needs no `AppHandle`. Kept apart so
    /// tests can exercise the same path the command and the triggers use.
    pub(crate) fn lock_local_state(&self) {
        // Every editor's temporary copy is synced once more, then deleted
        // before the keys are dropped.
        crate::document_commands::sync_and_stop_sessions(self);
        self.set_documents_drop_target(false);
        self.session.lock();
        // The door stays up if mirrored apps exist, but every non-Projects tool
        // now answers `locked`; a lock is exactly what makes that true.
        self.sync_door_transports();
        // Cached folder walks hold README text: do not keep it while locked.
        self.forget_summaries();
        self.hardening_on_locked();
    }
}

/// Drop the workspace: closes the database and zeroes the keys. Also cancels
/// an unlock still in flight. The webview reloads itself afterwards.
#[tauri::command]
#[specta::specta]
pub async fn vault_lock(app: tauri::AppHandle) -> IpcResult<()> {
    // Release the browsers without waiting for a sync that may still be
    // talking to a source. The loops notice the lock on their next check.
    app.state::<AppState>().connectors.stop_all();
    lock_vault(&app).await
}

#[tauri::command]
#[specta::specta]
pub async fn page_list(state: State<'_, AppState>) -> IpcResult<Vec<PageDto>> {
    state.with_workspace(|ws| Ok(ws.list_pages()?.into_iter().map(PageDto::from).collect()))
}

#[tauri::command]
#[specta::specta]
pub async fn page_create(
    state: State<'_, AppState>,
    title: String,
    project_id: Option<String>,
    parent_id: Option<String>,
) -> IpcResult<PageDto> {
    state.with_workspace(|_| Ok(()))?;
    let project = project_id.as_deref().map(parse_project_id).transpose()?;
    let parent = parent_id.as_deref().map(parse_page_id).transpose()?;
    state.with_workspace(|ws| Ok(ws.create_page(&title, project, parent)?.into()))
}

/// Put a page inside another page, or at the top level when `parent_id` is null.
#[tauri::command]
#[specta::specta]
pub async fn page_move(
    state: State<'_, AppState>,
    page_id: String,
    parent_id: Option<String>,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let parent = parent_id.as_deref().map(parse_page_id).transpose()?;
    state.with_page(&page_id, |ws, id| ws.move_page(id, parent))
}

/// Bring the search index up to date one batch at a time, releasing the vault
/// lock between batches so saves are never stuck behind a large first index.
fn refresh_index_in_batches(state: &AppState) -> IpcResult<()> {
    while state.with_workspace(|ws| ws.refresh_index_batch())? == horus_core::domain::INDEX_BATCH {}
    Ok(())
}

/// Index stale pages after unlock, one batch at a time, so the first search is
/// fast. Every batch takes and releases the vault lock, so saves are not stuck
/// behind it; a search that runs meanwhile still finishes the rest itself.
fn index_stale_pages(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    while state
        .with_workspace(|ws| ws.refresh_index_batch())
        .is_ok_and(|indexed| indexed == horus_core::domain::INDEX_BATCH)
    {
        std::thread::yield_now();
    }
}

/// Full-text search over page titles and content.
#[tauri::command]
#[specta::specta]
pub async fn search(state: State<'_, AppState>, query: String) -> IpcResult<Vec<SearchHitDto>> {
    refresh_index_in_batches(&state)?;
    state.with_workspace(|ws| {
        Ok(ws
            .search(&query)?
            .into_iter()
            .map(|hit| SearchHitDto {
                page: hit.page.into(),
                snippet: hit.snippet,
            })
            .collect())
    })
}

/// Pages that link to this one.
#[tauri::command]
#[specta::specta]
pub async fn page_backlinks(
    state: State<'_, AppState>,
    page_id: String,
) -> IpcResult<Vec<PageDto>> {
    refresh_index_in_batches(&state)?;
    state.with_page(&page_id, |ws, id| {
        Ok(ws.backlinks(id)?.into_iter().map(PageDto::from).collect())
    })
}

/// Pages whose text links to a schedule event.
#[tauri::command]
#[specta::specta]
pub async fn event_backlinks(
    state: State<'_, AppState>,
    event_id: String,
) -> IpcResult<Vec<PageDto>> {
    let id = parse_page_id(&event_id)?;
    refresh_index_in_batches(&state)?;
    state.with_workspace(|ws| {
        Ok(ws
            .event_backlinks(id)?
            .into_iter()
            .map(PageDto::from)
            .collect())
    })
}

/// Upcoming events the `[[` menu can offer as link targets, `limit` starting
/// from today, across every source. Not the merged calendar's hidden rule:
/// the menu names events in the owner's own vault.
#[tauri::command]
#[specta::specta]
pub async fn organizer_event_list(
    state: State<'_, AppState>,
    limit: u32,
) -> IpcResult<Vec<EventDto>> {
    let (from, to) = domain::reminders::horizon(domain::local_date_today(now_ms()));
    state.with_workspace(|ws| {
        Ok(ws
            .list_events_all(&from.to_string(), &to.to_string())?
            .into_iter()
            .take(limit as usize)
            .map(EventDto::from)
            .collect())
    })
}

/// Links between pages and their tags, for the graph.
#[tauri::command]
#[specta::specta]
pub async fn page_graph(state: State<'_, AppState>) -> IpcResult<PageGraphDto> {
    refresh_index_in_batches(&state)?;
    state.with_workspace(|ws| {
        let graph = ws.page_graph()?;
        Ok(PageGraphDto {
            links: graph
                .links
                .into_iter()
                .map(|(source, target)| PageLinkDto {
                    source: source.to_string(),
                    target: target.to_string(),
                })
                .collect(),
            tags: graph
                .tags
                .into_iter()
                .map(|(page, tag)| PageTagDto {
                    page_id: page.to_string(),
                    tag,
                })
                .collect(),
        })
    })
}

const MAX_URL_CHARS: usize = 2048;
const MAX_EXPORT_BYTES: usize = 20 * 1024 * 1024;

/// How long an opener gets to exit before it is left to finish on its own.
const OPEN_WAIT: Duration = Duration::from_secs(5);

/// How much of the start is checked for a NUL byte, as in the preview.
const TEXT_SNIFF_BYTES: usize = 8 * 1024;

/// The system's default program for a path or URL.
fn system_command(target: &std::ffi::OsStr) -> std::process::Command {
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        // Not `cmd /C start`: that would let the target be parsed as a command.
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    command.arg(target);
    command
}

/// Hand a path or URL to the system's default program for it.
pub(crate) fn open_with_system(target: &std::ffi::OsStr) -> IpcResult<()> {
    let mut child = system_command(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| IpcError::new(ErrorCode::Unavailable, "no program could open that"))?;
    // Reap the helper when it exits, without blocking the command.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// What opening a project path may try, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenStep {
    /// The desktop's default program for this file.
    System,
    /// The default program for plain text (`xdg-mime` plus `gtk-launch`).
    TextDefault,
    /// The folder that holds the file.
    Folder,
}

const OPEN_DIR: &[OpenStep] = &[OpenStep::System];
const OPEN_TEXT: &[OpenStep] = &[OpenStep::System, OpenStep::TextDefault, OpenStep::Folder];
const OPEN_OTHER: &[OpenStep] = &[OpenStep::System, OpenStep::Folder];

/// The steps for a path. A folder is already the last resort; a text file may
/// open in the default text app before its folder is shown.
fn open_steps(is_dir: bool, is_text: bool) -> &'static [OpenStep] {
    if is_dir {
        OPEN_DIR
    } else if is_text {
        OPEN_TEXT
    } else {
        OPEN_OTHER
    }
}

/// The preview's rule: text when the first 8 KB hold no NUL byte.
fn is_text_file(path: &std::path::Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::with_capacity(TEXT_SNIFF_BYTES);
    if file
        .take(TEXT_SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .is_err()
    {
        return false;
    }
    !head.contains(&0)
}

/// Run an opener and wait for its exit status, at most [`OPEN_WAIT`]. An
/// opener still running by then has started its program, so that counts as
/// success; opening a second program would be worse than waiting.
fn run_opener(mut command: std::process::Command) -> bool {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + OPEN_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {}
            Err(_) => return false,
        }
        if Instant::now() >= deadline {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// The default program for plain text, as `gtk-launch` wants it. `xdg-mime`
/// prints the `.desktop` id; without one there is nothing to try.
#[cfg(target_os = "linux")]
fn text_default_command(target: &std::ffi::OsStr) -> Option<std::process::Command> {
    let mut query = std::process::Command::new("xdg-mime");
    query
        .args(["query", "default", "text/plain"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = query.spawn().ok()?;
    // Same limit as the opener: a stuck lookup must not hold Open forever.
    let deadline = Instant::now() + OPEN_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || !is_desktop_id(&id) {
        return None;
    }
    let mut command = std::process::Command::new("gtk-launch");
    command.arg(id).arg(target);
    Some(command)
}

/// A plain `.desktop` file id, which `gtk-launch` cannot read as an option.
#[cfg(any(target_os = "linux", test))]
fn is_desktop_id(id: &str) -> bool {
    id.ends_with(".desktop")
        && id.len() > ".desktop".len()
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(not(target_os = "linux"))]
fn text_default_command(_target: &std::ffi::OsStr) -> Option<std::process::Command> {
    None
}

/// What "Open" ended up showing, so the screen can say when it fell back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OpenOutcome {
    /// The file or folder that was asked for.
    Opened,
    /// No program could open the file, so its folder was opened instead.
    OpenedFolder,
}

/// Open `file` with the best program available, trying the steps in order.
/// `target` is the path handed to the opener, which is the file or a folder.
fn open_project_path(file: &std::path::Path, target: &std::path::Path) -> IpcResult<OpenOutcome> {
    let is_dir = target.is_dir();
    let is_text = !is_dir && is_text_file(file);
    for step in open_steps(is_dir, is_text) {
        let opened = match step {
            OpenStep::System => run_opener(system_command(target.as_os_str())),
            OpenStep::TextDefault => {
                text_default_command(target.as_os_str()).is_some_and(run_opener)
            }
            OpenStep::Folder => {
                let folder = target.parent().unwrap_or(target);
                folder != target && run_opener(system_command(folder.as_os_str()))
            }
        };
        if opened {
            return Ok(if matches!(step, OpenStep::Folder) {
                OpenOutcome::OpenedFolder
            } else {
                OpenOutcome::Opened
            });
        }
    }
    Err(IpcError::new(
        ErrorCode::NoApp,
        "no app is set to open that file",
    ))
}

/// Whether `url` is a web or mail address that is safe to pass to the system.
fn is_external_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let scheme_ok = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && url.len() > scheme.len());
    scheme_ok && url.len() <= MAX_URL_CHARS && !url.chars().any(char::is_control)
}

/// Open a web link from a note in the system browser. Only http, https and
/// mailto addresses are accepted, so a note cannot launch a local file.
#[tauri::command]
#[specta::specta]
pub async fn open_external(state: State<'_, AppState>, url: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    if !is_external_url(&url) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only web and mail links can be opened",
        ));
    }
    open_with_system(std::ffi::OsStr::new(&url))
}

/// Open a file or folder of a project with the system's default program.
#[tauri::command]
#[specta::specta]
pub async fn project_open(
    state: State<'_, AppState>,
    project_id: String,
    rel_path: String,
) -> IpcResult<OpenOutcome> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    let path = state.with_projects(|store| store.project_path(id, &rel_path))?;
    // A program or launcher in a downloaded project could run if handed to
    // the system opener. Show its folder instead. No app for a file, or a
    // folder that cannot be opened, is reported once every step has failed.
    let (file, target) = if runs_when_opened(&path) {
        let folder = path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| path.clone());
        (folder.clone(), folder)
    } else {
        (path.clone(), path)
    };
    // Waiting for the opener takes seconds: never on the async threads.
    tauri::async_runtime::spawn_blocking(move || open_project_path(&file, &target))
        .await
        .map_err(|_| IpcError::internal())?
}

/// Files the system opener might execute rather than display.
fn runs_when_opened(path: &std::path::Path) -> bool {
    const LAUNCHERS: &[&str] = &[
        "desktop", "exe", "msi", "bat", "cmd", "com", "ps1", "vbs", "scr", "jar", "sh", "bash",
        "zsh", "fish", "run", "bin", "appimage", "app", "command", "pkg", "deb", "rpm", "lnk",
        "url", "py", "pl", "rb",
    ];
    if path.is_dir() {
        return false;
    }
    let by_name = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| LAUNCHERS.contains(&e.to_ascii_lowercase().as_str()));
    #[cfg(unix)]
    let by_mode = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let by_mode = false;
    by_name || by_mode
}

#[tauri::command]
#[specta::specta]
pub async fn project_rename(
    state: State<'_, AppState>,
    project_id: String,
    name: String,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    state.with_projects(|store| store.rename_project(id, &name))
}

/// Choose the project's folder again with the system dialog (it was moved or
/// renamed on disk). Returns false if the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn project_relink(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> IpcResult<bool> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    let Some(folder) = pick_folder(app).await? else {
        return Ok(false);
    };
    state.with_projects(|store| store.relink_project(id, &folder))?;
    state.forget_summary(id);
    Ok(true)
}

/// Save a page as a Markdown file where the user chooses, with the system's
/// save dialog. The file is a plain, unencrypted copy: that is the point of
/// exporting. Returns false if the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn export_markdown(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    suggested_name: String,
    markdown: String,
) -> IpcResult<bool> {
    state.with_workspace(|_| Ok(()))?;
    if markdown.len() > MAX_EXPORT_BYTES {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "the page is too large to export",
        ));
    }
    let name = export_file_name(&suggested_name);
    let chosen = tauri::async_runtime::spawn_blocking(move || -> Option<PathBuf> {
        // Debug builds can skip the dialog, so the flow can be tested unattended.
        #[cfg(debug_assertions)]
        if let Some(dir) = std::env::var_os("HORUS_SAVE_DIR") {
            return Some(PathBuf::from(dir).join(&name));
        }
        app.dialog()
            .file()
            .set_title("Export page as Markdown")
            .set_file_name(&name)
            .add_filter("Markdown", &["md"])
            .blocking_save_file()
            .and_then(|file| file.into_path().ok())
    })
    .await
    .map_err(|_| IpcError::internal())?;
    let Some(path) = chosen else {
        return Ok(false);
    };
    std::fs::write(&path, markdown).map_err(|_| {
        IpcError::new(
            ErrorCode::Unavailable,
            "the file could not be written there",
        )
    })?;
    Ok(true)
}

/// A safe file name for an export: no path separators or control characters.
fn export_file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // No leading dots either: the file should not come out hidden.
    let stem = cleaned.trim_matches(|c| c == '.' || c == ' ');
    let stem: String = stem.chars().take(80).collect();
    format!("{}.md", if stem.is_empty() { "Untitled" } else { &stem })
}

#[tauri::command]
#[specta::specta]
pub async fn page_rename(
    state: State<'_, AppState>,
    page_id: String,
    title: String,
) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.rename_page(id, &title))
}

/// Mark a page, or clear the mark, as Private. Private pages and their
/// subpages are invisible to every paired app, whatever its scopes.
#[tauri::command]
#[specta::specta]
pub async fn page_set_private(
    state: State<'_, AppState>,
    page_id: String,
    is_private: bool,
) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.set_page_private(id, is_private))
}

#[tauri::command]
#[specta::specta]
pub async fn page_set_pinned(
    state: State<'_, AppState>,
    page_id: String,
    pinned: bool,
) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.set_page_pinned(id, pinned))
}

/// Move a page to the trash; it can be restored for 30 days.
#[tauri::command]
#[specta::specta]
pub async fn page_trash(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.trash_page(id))
}

#[tauri::command]
#[specta::specta]
pub async fn page_restore(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.restore_page(id))
}

/// Remove a trashed page's content for good.
#[tauri::command]
#[specta::specta]
pub async fn page_purge(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.purge_page(id))
}

#[tauri::command]
#[specta::specta]
pub async fn page_trash_list(state: State<'_, AppState>) -> IpcResult<Vec<PageDto>> {
    state.with_workspace(|ws| Ok(ws.list_trash()?.into_iter().map(PageDto::from).collect()))
}

#[tauri::command]
#[specta::specta]
pub async fn project_list(state: State<'_, AppState>) -> IpcResult<Vec<ProjectDto>> {
    state.with_projects(|store| {
        Ok(store
            .list_projects()?
            .into_iter()
            .map(ProjectDto::from)
            .collect())
    })
}

/// Ask the user for a folder with the system's own dialog and add it as a
/// project. The webview never supplies a path, so a compromised page cannot
/// point Horus at an arbitrary folder. Returns `None` if the dialog was
/// cancelled.
#[tauri::command]
#[specta::specta]
pub async fn project_add(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> IpcResult<Option<ProjectDto>> {
    state.with_workspace(|_| Ok(()))?;
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    state.with_projects(|store| Ok(Some(store.add_project(&folder)?.into())))
}

pub(crate) async fn pick_folder(app: tauri::AppHandle) -> IpcResult<Option<PathBuf>> {
    // Debug builds can skip the dialog, so the flow can be tested unattended.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("HORUS_PICK_FOLDER") {
        return Ok(Some(dir.into()));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a project folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| IpcError::internal())?;
    match picked {
        None => Ok(None),
        Some(folder) => folder
            .into_path()
            .map(Some)
            .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a local folder")),
    }
}

/// Remove a project from Horus. Nothing on disk is touched.
#[tauri::command]
#[specta::specta]
pub async fn project_remove(state: State<'_, AppState>, project_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    state.with_projects(|store| store.remove_project(id))?;
    state.forget_summary(id);
    Ok(())
}

/// The contents of one folder of a project ("" is the project folder itself).
#[tauri::command]
#[specta::specta]
pub async fn project_entries(
    state: State<'_, AppState>,
    project_id: String,
    rel_dir: String,
) -> IpcResult<Vec<FileEntryDto>> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    state.with_projects(|store| {
        Ok(store
            .project_entries(id, &rel_dir)?
            .into_iter()
            .map(FileEntryDto::from)
            .collect())
    })
}

#[derive(Debug, Serialize, Type)]
pub struct ReadmeDto {
    /// The file the excerpt came from, e.g. "README.md".
    pub name: String,
    /// The first ~2 KB, cut at a word.
    pub excerpt: String,
}

#[derive(Debug, Serialize, Type)]
pub struct LanguageDto {
    pub name: String,
    /// Total size of this language's files; the bar is drawn by bytes.
    pub bytes: f64,
    pub files: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectSummaryDto {
    pub readme: Option<ReadmeDto>,
    /// Top 5 languages by bytes, then "Other".
    pub languages: Vec<LanguageDto>,
    pub files: f64,
    pub dirs: f64,
    pub bytes: f64,
    /// Newest file modification time, Unix milliseconds.
    pub modified_at: Option<f64>,
    /// True when the walk stopped at its 50,000-entry cap.
    pub truncated: bool,
}

impl From<&FolderSummary> for ProjectSummaryDto {
    fn from(s: &FolderSummary) -> Self {
        Self {
            readme: s.readme.clone().map(|r| ReadmeDto {
                name: r.name,
                excerpt: r.excerpt,
            }),
            languages: s
                .languages
                .iter()
                .map(|l| LanguageDto {
                    name: l.name.clone(),
                    bytes: l.bytes as f64,
                    files: l.files as f64,
                })
                .collect(),
            files: s.files as f64,
            dirs: s.dirs as f64,
            bytes: s.bytes as f64,
            modified_at: s.modified_at.map(|ms| ms as f64),
            truncated: s.truncated,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct CommitDto {
    /// Short hash.
    pub hash: String,
    pub subject: String,
    pub author: String,
    /// Commit time, Unix milliseconds.
    pub at: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct ChangedFileDto {
    /// Relative to the project folder, `/` separated.
    pub path: String,
    /// Git's two-letter code, e.g. " M" or "??".
    pub status: String,
}

#[derive(Debug, Serialize, Type)]
pub struct GitInfoDto {
    /// The current branch, or null on a detached HEAD.
    pub branch: Option<String>,
    /// Newest first, at most 10.
    pub commits: Vec<CommitDto>,
    pub changed: Vec<ChangedFileDto>,
}

impl From<domain::GitInfo> for GitInfoDto {
    fn from(g: domain::GitInfo) -> Self {
        Self {
            branch: g.branch,
            commits: g
                .commits
                .into_iter()
                .map(|c| CommitDto {
                    hash: c.hash,
                    subject: c.subject,
                    author: c.author,
                    at: c.at as f64,
                })
                .collect(),
            changed: g
                .changed
                .into_iter()
                .map(|c| ChangedFileDto {
                    path: c.path,
                    status: c.status,
                })
                .collect(),
        }
    }
}

/// The project's folder walk: the cached one while it is still valid, else a
/// fresh walk. Walking a large folder is slow, so it keeps off the async
/// worker threads.
async fn cached_walk(state: &AppState, id: Uuid) -> IpcResult<Arc<FolderSummary>> {
    let root = state.with_projects(|store| store.project_root(id))?;
    let modified = domain::folder_modified_ms(&root);
    if let Some(cached) = state.cached_summary(id, modified) {
        return Ok(cached);
    }
    // One walk per project at a time: a request that arrives while another is
    // walking waits here, then finds its result in the cache.
    let gate = state.walk_gate(id);
    let _running = gate.lock().await;
    if let Some(cached) = state.cached_summary(id, modified) {
        return Ok(cached);
    }
    let walked = tauri::async_runtime::spawn_blocking(move || domain::folder_summary(&root))
        .await
        .map_err(|_| IpcError::internal())?;
    let walked = Arc::new(walked);
    state.store_summary(id, modified, walked.clone());
    Ok(walked)
}

#[tauri::command]
#[specta::specta]
pub async fn project_summary(
    state: State<'_, AppState>,
    project_id: String,
) -> IpcResult<ProjectSummaryDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    Ok(ProjectSummaryDto::from(
        &*cached_walk(state.inner(), id).await?,
    ))
}

/// Every file of the project, for quick open and the recent-files list. Uses
/// the same walk as the summary.
#[tauri::command]
#[specta::specta]
pub async fn project_files(
    state: State<'_, AppState>,
    project_id: String,
) -> IpcResult<Vec<ProjectFileDto>> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    Ok(cached_walk(state.inner(), id)
        .await?
        .file_list
        .iter()
        .cloned()
        .map(ProjectFileDto::from)
        .collect())
}

/// A text file of the project for the preview pane, at most 256 KB. Binary
/// files come back flagged; anything outside the folder or skipped by the walk
/// is refused.
#[tauri::command]
#[specta::specta]
pub async fn project_read_text(
    state: State<'_, AppState>,
    project_id: String,
    rel_path: String,
) -> IpcResult<TextPreviewDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    let root = state.with_projects(|store| store.project_root(id))?;
    let preview = tauri::async_runtime::spawn_blocking(move || domain::read_text(&root, &rel_path))
        .await
        .map_err(|_| IpcError::internal())?;
    Ok(preview?.into())
}

/// A picture of the project as a `data:` URL (PNG, JPEG, GIF or WebP, up to
/// 5 MB, judged by its bytes). Anything else is refused.
#[tauri::command]
#[specta::specta]
pub async fn project_read_image(
    state: State<'_, AppState>,
    project_id: String,
    rel_path: String,
) -> IpcResult<String> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    let root = state.with_projects(|store| store.project_root(id))?;
    let image = tauri::async_runtime::spawn_blocking(move || domain::read_image(&root, &rel_path))
        .await
        .map_err(|_| IpcError::internal())?;
    Ok(image?)
}

/// Read-only git facts: branch, recent commits and uncommitted changes. Null
/// when the folder is not a repository or git is not installed.
#[tauri::command]
#[specta::specta]
pub async fn project_git(
    state: State<'_, AppState>,
    project_id: String,
) -> IpcResult<Option<GitInfoDto>> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    // A folder that is not on this device has no git facts to show.
    let root = match state.with_projects(|store| store.project_root(id)) {
        Ok(root) => root,
        Err(e) if e.code == ErrorCode::Unavailable => return Ok(None),
        Err(e) => return Err(e),
    };
    // The commands may take up to five seconds: never on the async threads.
    let info = tauri::async_runtime::spawn_blocking(move || domain::git_info(&root))
        .await
        .map_err(|_| IpcError::internal())?;
    Ok(info.map(GitInfoDto::from))
}

/// Where the vault lives on this device, so the user can see and back it up.
#[tauri::command]
#[specta::specta]
pub async fn vault_location(state: State<'_, AppState>) -> IpcResult<String> {
    Ok(state.data_dir.to_string_lossy().into_owned())
}

#[tauri::command]
#[specta::specta]
pub async fn page_load(state: State<'_, AppState>, page_id: String) -> IpcResult<PageStateDto> {
    // Check lock status before looking at the input.
    let id = {
        state.with_workspace(|_| Ok(()))?;
        parse_page_id(&page_id)?
    };
    state.with_workspace(|ws| Ok(ws.load_page(id)?.into()))
}

/// Append one Yjs update (base64) to a page.
#[tauri::command]
#[specta::specta]
pub async fn page_append_update(
    state: State<'_, AppState>,
    page_id: String,
    update: String,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    let bytes = B64
        .decode(update)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "update is not valid base64"))?;
    state.with_workspace(|ws| ws.append_update(id, &bytes))
}

/// Called when the editor for a page closes, after its edits were saved:
/// folds the page's pending updates into the compacted state.
#[tauri::command]
#[specta::specta]
pub async fn page_close(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    state.with_workspace(|ws| ws.compact_page(id))
}

/// The webview's answer to a window close request: `saved` is false if its
/// edits could not be saved, in which case the window stays open.
#[tauri::command]
#[specta::specta]
pub async fn app_close_ready(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
    saved: bool,
) -> IpcResult<()> {
    state.close_pending.store(false, Ordering::SeqCst);
    if saved {
        window.destroy().map_err(|_| IpcError::internal())?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn organizer_source(state: State<'_, AppState>) -> IpcResult<Option<SourceDto>> {
    state.with_workspace(|ws| Ok(ws.get_source(VKLASS_SOURCE_ID)?.map(SourceDto::from)))
}

#[tauri::command]
#[specta::specta]
pub async fn organizer_events(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> IpcResult<Vec<EventDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_events(VKLASS_SOURCE_ID, &from, &to)?
            .into_iter()
            .map(EventDto::from)
            .collect())
    })
}

/// How many rows of the "What changed" list the UI gets.
const CHANGE_LIST_LIMIT: usize = 100;

/// What changed at this source's syncs, newest first. The "What changed"
/// list the Organizer shows; it grows as syncs detect changes and the
/// oldest rows fall off the limit.
#[tauri::command]
#[specta::specta]
pub async fn organizer_changes(
    state: State<'_, AppState>,
    source_id: String,
) -> IpcResult<Vec<ChangeDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_event_changes(&source_id, CHANGE_LIST_LIMIT)?
            .into_iter()
            .map(ChangeDto::from)
            .collect())
    })
}

/// Events of every source the owner has not hidden, between two days: the
/// merged calendar's data. The webview asks for a `YYYY-MM-DD` window no
/// wider than the screen's own two months.
#[tauri::command]
#[specta::specta]
pub async fn organizer_events_all(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> IpcResult<Vec<VisibleEventDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_events_visible(&from, &to)?
            .into_iter()
            .map(VisibleEventDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn organizer_sync_now(app: tauri::AppHandle) -> IpcResult<SyncDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.sync_schedule_now(&app)
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

/// Open a source page in the system browser. Only the school's and Google's
/// own HTTPS origins are accepted, so a compromised webview cannot hand any
/// URL to the operating system's URL handler.
#[tauri::command]
#[specta::specta]
pub async fn organizer_open_url(url: String) -> IpcResult<()> {
    if !source_url_allowed(&url) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "only Vklass and Google links can be opened",
        ));
    }
    open::that(url).map_err(|_| IpcError::new(ErrorCode::Unavailable, "the browser couldn't open"))
}

/// Every connector source this vault knows, with its "Hidden from apps" switch.
#[tauri::command]
#[specta::specta]
pub async fn source_list(state: State<'_, AppState>) -> IpcResult<Vec<SourceDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_sources()?
            .into_iter()
            .map(SourceDto::from)
            .collect())
    })
}

/// Keep one source out of what paired apps read, or let it through again.
#[tauri::command]
#[specta::specta]
pub async fn source_set_hidden(
    state: State<'_, AppState>,
    source_id: String,
    hidden: bool,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    state.with_workspace(|ws| ws.set_source_hidden(&source_id, hidden))
}

#[tauri::command]
#[specta::specta]
pub async fn connectors_list(state: State<'_, AppState>) -> IpcResult<Vec<ConnectorInfoDto>> {
    Ok([
        ("vklass", "Vklass", &state.connectors.vklass),
        ("google", "Google", &state.connectors.google),
    ]
    .into_iter()
    .map(|(id, name, host)| ConnectorInfoDto {
        id: id.to_owned(),
        name: name.to_owned(),
        available: host.available(),
    })
    .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn connector_status(
    app: tauri::AppHandle,
    connector_id: String,
) -> IpcResult<ConnectorStatusDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let host = state.connectors.get(&connector_id).ok_or_else(|| {
            IpcError::new(
                ErrorCode::InvalidInput,
                format!("unknown connector: {connector_id}"),
            )
        })?;
        if !host.available() {
            return Ok(ConnectorStatusDto {
                available: false,
                configured: false,
                has_session: false,
                running: false,
                message: None,
            });
        }
        host.status()
            .map(|status| ConnectorStatusDto::from_status(status, true))
            .map_err(IpcError::from)
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn vklass_status(app: tauri::AppHandle) -> IpcResult<ConnectorStatusDto> {
    connector_status(app, "vklass".to_owned()).await
}

/// The first live Keys entry marked as used by Vklass, if there is one.
fn vklass_key(ws: &Workspace) -> Option<KeySummary> {
    ws.list_keys()
        .ok()?
        .into_iter()
        .find(|key| key.used_by.as_deref() == Some("Vklass"))
}

/// Keep exactly one Keys entry for the Vklass sign-in: update it in place, or
/// create it the first time. Called only after `check_auth` has passed.
fn upsert_vklass_key(ws: &mut Workspace, username: &str, password: &str) -> horus_core::Result<()> {
    match vklass_key(ws) {
        Some(key) => {
            ws.update_key(
                key.id,
                KeyUpdate {
                    name: key.name,
                    kind: KeyKind::Password,
                    username: Some(username.to_owned()),
                    url: key.url,
                    secret: Some(Secret::new(password.to_owned())),
                    notes: key.notes,
                    used_by: Some("Vklass".to_owned()),
                },
            )?;
        }
        None => {
            ws.create_key(KeyInput {
                name: "Vklass sign-in".to_owned(),
                kind: KeyKind::Password,
                username: Some(username.to_owned()),
                url: None,
                secret: Secret::new(password.to_owned()),
                notes: None,
                used_by: Some("Vklass".to_owned()),
            })?;
        }
    }
    Ok(())
}

/// Move the Vklass Keys entry to the trash, where it can still be restored.
fn trash_vklass_key(ws: &mut Workspace) -> horus_core::Result<()> {
    if let Some(key) = vklass_key(ws) {
        ws.trash_key(key.id)?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn vklass_set_credentials(
    app: tauri::AppHandle,
    username: String,
    password: String,
) -> IpcResult<ConnectorStatusDto> {
    let username = username.trim().to_owned();
    if username.is_empty() || password.is_empty() {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "both the username and the password are required",
        ));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let status = state
            .connectors
            .vklass
            .set_credentials(&username, &password)
            .map_err(IpcError::from)?;
        // Only now, after the connector proved the sign-in, does Keys learn it.
        state.with_workspace(|ws| upsert_vklass_key(ws, &username, &password))?;
        Ok(ConnectorStatusDto::from_status(status, true))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn vklass_sign_out(
    app: tauri::AppHandle,
    remove_credentials: bool,
) -> IpcResult<ConnectorStatusDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let status = state
            .connectors
            .vklass
            .sign_out(remove_credentials)
            .map_err(IpcError::from)?;
        if remove_credentials {
            // Recoverable from the Keys trash, not gone for good.
            state.with_workspace(trash_vklass_key)?;
        }
        Ok(ConnectorStatusDto::from_status(status, true))
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn mail_status(
    state: State<'_, AppState>,
    source_id: Option<String>,
) -> IpcResult<MailStatusDto> {
    let source = check_source(source_id.as_deref())?;
    state.with_workspace(|ws| {
        let status = match source {
            Some(source) => ws.mail_status(source)?,
            None => ws.mail_status_all()?,
        };
        Ok(status.into())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn mail_unread_total(state: State<'_, AppState>) -> IpcResult<f64> {
    state.with_workspace(|ws| Ok(ws.mail_unread_total()? as f64))
}

#[tauri::command]
#[specta::specta]
pub async fn mail_notifications(
    state: State<'_, AppState>,
    source_id: Option<String>,
) -> IpcResult<Vec<NotificationDto>> {
    let source = check_source(source_id.as_deref())?;
    state.with_workspace(|ws| {
        Ok(ws
            .list_notifications_for(source, 100)?
            .into_iter()
            .map(NotificationDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn mail_messages(
    state: State<'_, AppState>,
    source_id: Option<String>,
) -> IpcResult<Vec<MessageDto>> {
    let source = check_source(source_id.as_deref())?;
    state.with_workspace(|ws| {
        Ok(ws
            .list_messages_for(source, 100)?
            .into_iter()
            .map(MessageDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn mail_sync_source(app: tauri::AppHandle, source_id: String) -> IpcResult<MailSyncDto> {
    let source = check_source(Some(&source_id))?.ok_or_else(|| {
        IpcError::new(
            ErrorCode::InvalidInput,
            "choose a source to sync, or sync each source",
        )
    })?;
    if source == "classroom" {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "the Classroom source is not scheduled; use the Connector tab",
        ));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.sync_mail_source(&app, source)
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

/// Kept for callers that sync Vklass explicitly.
#[tauri::command]
#[specta::specta]
pub async fn mail_sync_now(app: tauri::AppHandle) -> IpcResult<MailSyncDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.sync_mail_now(&app)
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

fn check_source(source_id: Option<&str>) -> IpcResult<Option<&'static str>> {
    match source_id {
        None => Ok(None),
        Some(id) => SourceSpec::get(id)
            .map(|source| Some(source.id))
            .ok_or_else(|| IpcError::new(ErrorCode::InvalidInput, format!("unknown source: {id}"))),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn mail_mark_notification_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_notification_seen(&id))?;
    emit_mail_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn mail_mark_message_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_message_seen(&id))?;
    emit_mail_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn mail_mark_all_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_all_mail_seen())?;
    emit_mail_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn connector_call(
    app: tauri::AppHandle,
    connector_id: String,
    tool: String,
    args: String,
) -> IpcResult<String> {
    let value: Value = serde_json::from_str(&args)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "arguments are not valid JSON"))?;
    if !value.is_object() {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "arguments must be a JSON object",
        ));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let host = state.connectors.get(&connector_id).ok_or_else(|| {
            IpcError::new(
                ErrorCode::InvalidInput,
                format!("unknown connector: {connector_id}"),
            )
        })?;
        if !host.available() {
            return Err(IpcError::new(
                ErrorCode::Unavailable,
                format!(
                    "The {} connector isn't installed for this build.",
                    host.display_name()
                ),
            ));
        }
        host.call_test(&tool, value).map_err(IpcError::from)
    })
    .await;
    match result {
        Ok(Ok(value)) => Ok(serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".into())),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(IpcError::internal()),
    }
}

async fn sign_in_call(
    app: tauri::AppHandle,
    connector_id: String,
    tool: &'static str,
) -> IpcResult<SignInStatusDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        let host = state.connectors.get(&connector_id).ok_or_else(|| {
            IpcError::new(
                ErrorCode::InvalidInput,
                format!("unknown connector: {connector_id}"),
            )
        })?;
        if !host.available() {
            return Err(IpcError::new(
                ErrorCode::Unavailable,
                format!(
                    "The {} connector isn't installed for this build.",
                    host.display_name()
                ),
            ));
        }
        let value = host
            .call_sign_in(tool, serde_json::json!({}))
            .map_err(IpcError::from)?;
        serde_json::from_value::<SignInStatusDto>(value).map_err(|_| {
            IpcError::new(
                ErrorCode::Unavailable,
                "the connector sent an unexpected sign-in state",
            )
        })
    })
    .await;
    match result {
        Ok(result) => result,
        Err(_) => Err(IpcError::internal()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn connector_sign_in_start(
    app: tauri::AppHandle,
    connector_id: String,
) -> IpcResult<SignInStatusDto> {
    sign_in_call(app, connector_id, "sign_in_start").await
}

#[tauri::command]
#[specta::specta]
pub async fn connector_sign_in_status(
    app: tauri::AppHandle,
    connector_id: String,
) -> IpcResult<SignInStatusDto> {
    sign_in_call(app, connector_id, "sign_in_status").await
}

#[tauri::command]
#[specta::specta]
pub async fn connector_sign_in_finish(
    app: tauri::AppHandle,
    connector_id: String,
) -> IpcResult<SignInStatusDto> {
    sign_in_call(app, connector_id, "sign_in_finish").await
}

#[tauri::command]
#[specta::specta]
pub async fn connector_sign_in_cancel(
    app: tauri::AppHandle,
    connector_id: String,
) -> IpcResult<SignInStatusDto> {
    sign_in_call(app, connector_id, "sign_in_cancel").await
}

fn source_url_allowed(url: &str) -> bool {
    [
        "https://app.vklass.se/",
        "https://cal.vklass.se/",
        "https://www.vklass.se/",
        "https://mail.google.com/",
        "https://classroom.google.com/",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
        && !url.chars().any(char::is_control)
}

fn emit_organizer_changed(app: &tauri::AppHandle) {
    let _ = app.emit("organizer://changed", ());
}

fn emit_mail_changed(app: &tauri::AppHandle) {
    let _ = app.emit("inbox://changed", ());
}

fn emit_mail_new(app: &tauri::AppHandle, source: &str, count: usize) {
    let _ = app.emit(
        "inbox://new",
        serde_json::json!({ "source": source, "count": count }),
    );
}

fn wait_while_unlocked(state: &AppState, duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if !state.session.is_unlocked() || !state.connectors.is_enabled() {
            return false;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    true
}

/// The reminders loop's wait: it ignores the connectors switch, because a
/// reminder depends only on events already stored, and stops at a lock.
fn wait_while_unlocked_reminders(state: &AppState, duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if !state.session.is_unlocked() {
            return false;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    true
}

fn poll_interval() -> Duration {
    let seconds = std::env::var("HORUS_VKLASS_POLL_SCHEDULE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(900)
        .clamp(60, 24 * 60 * 60);
    Duration::from_secs(seconds)
}

fn inbox_poll_interval() -> Duration {
    let seconds = std::env::var("HORUS_VKLASS_POLL_INBOX_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(180)
        .clamp(60, 24 * 60 * 60);
    Duration::from_secs(seconds)
}

fn gmail_poll_interval() -> Duration {
    let seconds = std::env::var("HORUS_GMAIL_POLL_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(120)
        .clamp(60, 600);
    Duration::from_secs(seconds)
}

/// Spread polls by ±20% so several Horus windows do not tick together.
fn jitter(base: Duration) -> Duration {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos() as u64)
        .unwrap_or(0);
    let percent = 80 + (nanos % 41);
    Duration::from_millis((base.as_millis() as u64).saturating_mul(percent) / 100)
}

fn schedule_days_ahead() -> i64 {
    std::env::var("HORUS_VKLASS_SCHEDULE_DAYS_AHEAD")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(60)
        .clamp(1, 365)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vault at `dir`, left unlocked in `state`'s session.
    fn unlocked_state(dir: &std::path::Path) -> AppState {
        let state = AppState::new(dir.to_path_buf(), None, Connectors::unavailable()).unwrap();
        let workspace = Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            vault::KdfParams::OWASP_MIN,
        )
        .unwrap();
        let (_, ticket) = state.session().begin().unwrap();
        assert!(state.session().finish(ticket.unwrap(), Some(workspace)));
        state
    }

    #[test]
    fn the_door_starts_with_the_first_pair_and_stops_with_the_last_revoke() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let (socket, _port) = crate::door_server::paths(dir.path());

        // No app yet: the door is off.
        state.sync_door_transports();
        assert!(!socket.exists());

        // The first pairing starts it, with no relock needed.
        let app_id = state
            .door_workspace(|ws| {
                let (app, _token) = horus_core::door::apps::create(
                    ws.store().conn(),
                    "Claude Code",
                    horus_core::door::AppScopes::life_read(),
                    false,
                    1,
                )?;
                Ok(app.id)
            })
            .unwrap();
        state.sync_door_transports();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(socket.exists(), "the socket appears after the first pair");

        // Revoking the last app closes the door and removes the socket.
        state
            .door_workspace(|ws| horus_core::door::apps::revoke(ws.store().conn(), app_id, 2))
            .unwrap();
        state.sync_door_transports();
        let deadline = Instant::now() + Duration::from_secs(5);
        while socket.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!socket.exists(), "the socket is gone after the last revoke");
    }

    /// Pair an app that may use Projects, the way the pairing command does:
    /// the vault row and the mirror row in one session-held closure.
    fn pair_projects_app(state: &AppState, name: &str) -> (horus_core::door::App, String) {
        state
            .door_workspace(|ws| {
                let scopes = horus_core::door::AppScopes {
                    sections: std::collections::BTreeSet::from([
                        horus_core::door::scopes::PROJECTS_READ.to_owned(),
                    ]),
                    ..Default::default()
                };
                let (app, token) =
                    horus_core::door::apps::create(ws.store().conn(), name, scopes, false, 1)?;
                state.mirror_app(ws, &app)?;
                Ok((app, token))
            })
            .unwrap()
    }

    #[test]
    fn the_projects_mirror_follows_pair_and_lock_and_keeps_the_door_up() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let (socket, _port) = crate::door_server::paths(dir.path());

        let _paired = pair_projects_app(&state, "Agent");
        assert_eq!(state.mirror_app_count(), 1);

        // Lock: the vault is closed, the mirror remains, and the door keeps
        // serving Projects because a mirrored app exists.
        state.session().lock();
        assert!(!state.is_unlocked());
        assert_eq!(state.mirror_app_count(), 1);
        state.sync_door_transports();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(socket.exists(), "the door stays up while locked");
        state.stop_door_transports();
    }

    #[test]
    fn a_revoke_that_lands_before_a_lock_is_never_lost() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let (app, token) = pair_projects_app(&state, "Agent");
        assert_eq!(state.mirror_app_count(), 1);

        // Revoke exactly as the command does: the vault write and the mirror
        // write share the session-held closure.
        state
            .door_workspace(|ws| {
                horus_core::door::apps::revoke(ws.store().conn(), app.id, 2)?;
                let revoked = horus_core::door::apps::get(ws.store().conn(), app.id)?
                    .ok_or_else(|| horus_core::Error::InvalidInput("no such app".into()))?;
                state.mirror_app(ws, &revoked)
            })
            .unwrap();
        assert_eq!(state.mirror_app_count(), 0);

        // Lock now. The token must not come back to life from a stale mirror.
        state.session().lock();
        let store = state.projects();
        let error = horus_core::projects::mirror::authenticate(store.conn(), &token).unwrap_err();
        assert_eq!(error.code, horus_core::door::DoorErrorCode::Unauthorized);
    }

    #[test]
    fn only_source_urls_reach_the_browser() {
        assert!(source_url_allowed(
            "https://app.vklass.se/Calendar/Lecture/1"
        ));
        assert!(source_url_allowed("https://cal.vklass.se/"));
        assert!(source_url_allowed(
            "https://mail.google.com/mail/u/0/#inbox/abc"
        ));
        assert!(source_url_allowed("https://classroom.google.com/u/0/c/abc"));
        assert!(!source_url_allowed("http://app.vklass.se/"));
        assert!(!source_url_allowed("https://app.vklass.se.evil.test/"));
        assert!(!source_url_allowed(
            "https://evil.test/?next=https://app.vklass.se/"
        ));
        assert!(!source_url_allowed("https://mail.google.com.evil.test/"));
        assert!(!source_url_allowed("https://app.vklass.se/\nnext"));
    }

    #[test]
    fn locked_state_rejects_data_access() {
        let dir = tempfile::tempdir().unwrap();
        let state =
            AppState::new(dir.path().to_path_buf(), None, Connectors::unavailable()).unwrap();
        let err = state.with_workspace(|ws| ws.list_pages()).unwrap_err();
        assert_eq!(err.code, ErrorCode::Locked);
        assert!(matches!(
            vault_status_of(&state).unwrap(),
            VaultStatus::NoVault
        ));
    }

    #[test]
    fn the_vklass_sign_in_is_created_once_then_updated() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        state
            .with_workspace(|ws| upsert_vklass_key(ws, "alice", "first"))
            .unwrap();
        state
            .with_workspace(|ws| upsert_vklass_key(ws, "alice", "second"))
            .unwrap();
        let keys = state.with_workspace(|ws| ws.list_keys()).unwrap();
        let ours: Vec<_> = keys
            .into_iter()
            .filter(|key| key.used_by.as_deref() == Some("Vklass"))
            .collect();
        assert_eq!(
            ours.len(),
            1,
            "a second save updates instead of duplicating"
        );
        assert_eq!(ours[0].name, "Vklass sign-in");
        assert_eq!(ours[0].kind, "password");
        assert_eq!(ours[0].username.as_deref(), Some("alice"));
        let secret = state
            .with_workspace(|ws| ws.key_secret(ours[0].id))
            .unwrap();
        assert_eq!(secret.expose(), "second");
    }

    #[test]
    fn signing_out_with_remove_moves_the_vklass_key_to_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        state
            .with_workspace(|ws| upsert_vklass_key(ws, "alice", "secret"))
            .unwrap();
        state.with_workspace(trash_vklass_key).unwrap();
        let live = state.with_workspace(|ws| ws.list_keys()).unwrap();
        assert!(live.is_empty(), "the entry leaves the list");
        let trash = state.with_workspace(|ws| ws.list_key_trash()).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].used_by.as_deref(), Some("Vklass"));
        assert_eq!(trash[0].username.as_deref(), Some("alice"));
    }

    #[test]
    fn only_web_and_mail_links_are_opened() {
        for ok in [
            "https://example.com/a?b=1#c",
            "http://x.y",
            "mailto:a@b.se",
            "HTTPS://EXAMPLE.COM",
        ] {
            assert!(is_external_url(ok), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "/etc/passwd",
            "javascript:alert(1)",
            "-flag",
            "https://",
            "https://a\nb",
            "smb://server/share",
            " https://example.com",
        ] {
            assert!(!is_external_url(bad), "{bad}");
        }
        assert!(!is_external_url(&format!(
            "https://{}",
            "a".repeat(MAX_URL_CHARS)
        )));
    }

    #[test]
    fn programs_and_launchers_are_not_opened_directly() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, "x").unwrap();
            path
        };
        assert!(!runs_when_opened(&write("notes.md")));
        assert!(!runs_when_opened(dir.path()));
        for name in ["evil.desktop", "setup.EXE", "run.sh", "tool.AppImage"] {
            assert!(runs_when_opened(&write(name)), "{name}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = write("no-extension");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(runs_when_opened(&script));
        }
    }

    #[test]
    fn opening_a_file_tries_the_text_app_before_its_folder() {
        assert_eq!(
            open_steps(false, true),
            [OpenStep::System, OpenStep::TextDefault, OpenStep::Folder],
            "a text file may open in the default text app first"
        );
        assert_eq!(
            open_steps(false, false),
            [OpenStep::System, OpenStep::Folder],
            "a binary file skips the text app"
        );
        assert_eq!(
            open_steps(true, false),
            [OpenStep::System],
            "a folder has no fallback but itself"
        );
    }

    #[test]
    fn text_is_judged_by_a_nul_byte_in_the_first_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("main.rs");
        std::fs::write(&text, "fn main() {}\n").unwrap();
        assert!(is_text_file(&text));
        let binary = dir.path().join("blob.bin");
        std::fs::write(&binary, [b'a', 0, b'b']).unwrap();
        assert!(!is_text_file(&binary));
        assert!(!is_text_file(&dir.path().join("missing")));
    }

    #[test]
    fn only_plain_desktop_ids_reach_gtk_launch() {
        assert!(is_desktop_id("nvim.desktop"));
        assert!(is_desktop_id("org.gnome.TextEditor.desktop"));
        for bad in [
            "",
            ".desktop",
            "--help.desktop",
            "-x.desktop",
            "nvim",
            "a b.desktop",
            "../x.desktop",
        ] {
            assert!(!is_desktop_id(bad), "{bad}");
        }
    }

    #[test]
    fn export_names_cannot_leave_the_chosen_folder() {
        assert_eq!(export_file_name("Chemistry IA"), "Chemistry IA.md");
        assert_eq!(export_file_name("../../etc/passwd"), "etc passwd.md");
        assert_eq!(export_file_name("a/b\\c:d"), "a b c d.md");
        assert_eq!(export_file_name("  ..  "), "Untitled.md");
        assert_eq!(export_file_name(""), "Untitled.md");
    }

    #[test]
    fn error_codes_are_stable_strings() {
        let json = serde_json::to_string(&IpcError::locked()).unwrap();
        assert_eq!(json, r#"{"code":"locked","message":"the vault is locked"}"#);
        let wrong = IpcError::from(horus_core::Error::WrongPassphrase);
        assert_eq!(wrong.code, ErrorCode::WrongPassphrase);
    }

    #[test]
    fn the_reminders_guard_blocks_a_second_loop_start() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        assert!(!state.reminders_scheduler.load(Ordering::SeqCst));
        // The swap guard, exactly as the loop's first line uses it: the first
        // caller wins and the second is a no-op.
        assert!(!state.reminders_scheduler.swap(true, Ordering::SeqCst));
        assert!(state.reminders_scheduler.swap(true, Ordering::SeqCst));
        // When the loop ends it frees the guard, so a later unlock starts anew.
        state.reminders_scheduler.store(false, Ordering::SeqCst);
        assert!(!state.reminders_scheduler.swap(true, Ordering::SeqCst));
    }

    #[test]
    fn the_reminders_wait_stops_at_a_lock() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        // Unlocked: the wait runs its course and reports true.
        assert!(wait_while_unlocked_reminders(
            &state,
            Duration::from_millis(50)
        ));
        // A lock ends the wait immediately: nothing may fire while locked.
        state.session().lock();
        assert!(!wait_while_unlocked_reminders(
            &state,
            Duration::from_millis(50)
        ));
        // And a locked tick is a no-op: the workspace is closed.
        assert!(state.with_workspace(|_| Ok(())).is_err());
    }

    #[test]
    fn the_change_summary_fires_once_per_launch_and_survives_a_re_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let source_id = horus_core::connectors::VKLASS_SOURCE_ID;
        state
            .with_workspace(|ws| ws.ensure_source(source_id, "vklass", "Vklass").map(|_| ()))
            .unwrap();

        // No changes yet: the first tick shows nothing.
        let first = state
            .with_workspace(|ws| state.take_change_summary(ws))
            .unwrap();
        assert_eq!(first, None);

        // A sync stores one moved lesson.
        state
            .with_workspace(|ws| {
                ws.detect_event_changes(
                    source_id,
                    &[vklass_event(
                        "a",
                        "Maths",
                        "2026-11-26T10:15:00+01:00",
                        None,
                    )],
                    &horus_core::connectors::CoveredWindow {
                        from: "2026-11-01".into(),
                        to: "2026-11-30".into(),
                    },
                )?;
                ws.upsert_events(
                    source_id,
                    &[vklass_event(
                        "a",
                        "Maths",
                        "2026-11-26T13:00:00+01:00",
                        None,
                    )],
                    &horus_core::connectors::CoveredWindow {
                        from: "2026-11-01".into(),
                        to: "2026-11-30".into(),
                    },
                )?;
                Ok(())
            })
            .unwrap();

        // The next tick shows the summary once and marks it shown.
        let shown = state
            .with_workspace(|ws| state.take_change_summary(ws))
            .unwrap();
        assert!(shown.unwrap_or_default().contains("While you were away"),);
        let shown_again = state
            .with_workspace(|ws| state.take_change_summary(ws))
            .unwrap();
        assert_eq!(shown_again, None, "the summary fires once per launch");

        // A simulated lock/unlock cycle restarts the loop with a fresh first
        // tick; the mark is persisted in the vault, so nothing repeats.
        state.session().lock();
        let workspace = Workspace::open(
            vault::unlock(
                dir.path(),
                &SecretString::from("correct horse battery".to_owned()),
            )
            .unwrap(),
        )
        .unwrap();
        let (_, ticket) = state.session().begin().unwrap();
        assert!(state.session().finish(ticket.unwrap(), Some(workspace)));
        let after = state
            .with_workspace(|ws| state.take_change_summary(ws))
            .unwrap();
        assert_eq!(after, None, "shown rows never repeat after re-unlock");
    }

    #[test]
    fn a_fired_reminder_survives_a_lock_and_unlock_in_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let source_id = horus_core::connectors::VKLASS_SOURCE_ID;
        state
            .with_workspace(|ws| ws.ensure_source(source_id, "vklass", "Vklass").map(|_| ()))
            .unwrap();
        state
            .with_workspace(|ws| {
                ws.upsert_events(
                    source_id,
                    &[vklass_event(
                        "c",
                        "Chemistry",
                        "2026-11-26T09:00:00+01:00",
                        None,
                    )],
                    &horus_core::connectors::CoveredWindow {
                        from: "2026-11-01".into(),
                        to: "2026-11-30".into(),
                    },
                )?;
                let events = ws.list_events(source_id, "2026-11-01", "2026-11-30")?;
                ws.mark_reminder_fired(&format!("{}:class-soon", events[0].id))
            })
            .unwrap();

        state.session().lock();
        let workspace = Workspace::open(
            vault::unlock(
                dir.path(),
                &SecretString::from("correct horse battery".to_owned()),
            )
            .unwrap(),
        )
        .unwrap();
        let (_, ticket) = state.session().begin().unwrap();
        assert!(state.session().finish(ticket.unwrap(), Some(workspace)));

        let fired = state.with_workspace(|ws| ws.fired_reminders()).unwrap();
        assert_eq!(fired.len(), 1, "the fired key outlives the lock");
    }

    /// One connector event, as the tests above store them.
    fn vklass_event(
        id: &str,
        title: &str,
        start: &str,
        location: Option<&str>,
    ) -> horus_core::connectors::ConnectorEvent {
        horus_core::connectors::ConnectorEvent {
            external_id: id.to_owned(),
            title: title.to_owned(),
            all_day: false,
            start: start.to_owned(),
            end: None,
            kind: "class".to_owned(),
            cancelled: false,
            location: location.map(|l| l.to_owned()),
            description: None,
            url: None,
            updated_at: None,
        }
    }
}
