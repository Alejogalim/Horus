//! Thin IPC layer: parse input, call `horus-core`, map the result.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use horus_core::connectors::{ConnectorStatus, VKLASS_SOURCE_ID};
use horus_core::domain::{
    self, inbox_since, BackupInfo, FileEntry, InboxMessage, InboxNotification, InboxStatus,
    OrganizerEvent, PageState, PageSummary, ProjectSummary, SourceSummary, Workspace,
    STATUS_NEEDS_AUTH, STATUS_SYNCING,
};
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

type IpcResult<T> = Result<T, IpcError>;

/// Lock status lives in `session`: it holds the open workspace only while
/// unlocked, so while locked no data command can reach anything.
pub struct AppState {
    data_dir: PathBuf,
    session: Session<Workspace>,
    pub connectors: Connectors,
    /// One background poll loop per unlocked session.
    scheduler: AtomicBool,
    /// The inbox has its own slower/faster cadence than the schedule.
    inbox_scheduler: AtomicBool,
    /// Gmail has its own faster cadence and may coalesce overlapping syncs.
    gmail_scheduler: AtomicBool,
    gmail_inflight: AtomicBool,
    /// Set while a window close waits for the webview to save its edits.
    pub close_pending: AtomicBool,
}

impl AppState {
    pub fn new(data_dir: PathBuf, connectors: Connectors) -> Self {
        Self {
            data_dir,
            session: Session::new(),
            connectors,
            scheduler: AtomicBool::new(false),
            inbox_scheduler: AtomicBool::new(false),
            gmail_scheduler: AtomicBool::new(false),
            gmail_inflight: AtomicBool::new(false),
            close_pending: AtomicBool::new(false),
        }
    }

    /// Start the connector poll loop after an unlock. A no-op if it is already
    /// running or the Python connector is not installed.
    pub fn start_background(&self, app: tauri::AppHandle) {
        // A loop from the previous unlock may still be finishing its last
        // poll; resuming lets it continue instead of starting a second one.
        self.connectors.resume_all();
        if self.connectors.vklass.available() {
            self.start_schedule_loop(app.clone());
            self.start_inbox_loop(app.clone());
        }
        self.start_gmail_loop(app);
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
                    if !state.session.is_unlocked() {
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

    fn start_inbox_loop(&self, app: tauri::AppHandle) {
        if self.inbox_scheduler.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let interval = inbox_poll_interval();
            let mut first = true;
            loop {
                {
                    let state = app.state::<AppState>();
                    if !state.session.is_unlocked() {
                        break;
                    }
                    if !first && !wait_while_unlocked(&state, interval) {
                        break;
                    }
                }
                first = false;
                let state = app.state::<AppState>();
                let _ = state.sync_inbox_now(&app);
            }
            let state = app.state::<AppState>();
            state.connectors.vklass.stop();
            state.inbox_scheduler.store(false, Ordering::SeqCst);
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
                    if !state.session.is_unlocked() {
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
    pub fn sync_inbox_source(
        &self,
        app: &tauri::AppHandle,
        source_id: &str,
    ) -> IpcResult<InboxSyncDto> {
        match source_id {
            VKLASS_SOURCE_ID => self.sync_vklass_inbox(app),
            "gmail" => self.sync_gmail_inbox(app, true),
            other => Err(IpcError::new(
                ErrorCode::InvalidInput,
                format!("{other} is not a schedulable inbox source"),
            )),
        }
    }

    /// Kept for the existing Vklass loop and old callers.
    pub fn sync_inbox_now(&self, app: &tauri::AppHandle) -> IpcResult<InboxSyncDto> {
        self.sync_inbox_source(app, VKLASS_SOURCE_ID)
    }

    /// One Gmail sync: at most one at a time. A background poll that finds one
    /// in flight is dropped; a manual call reports busy.
    pub fn sync_gmail_inbox(
        &self,
        app: &tauri::AppHandle,
        refresh: bool,
    ) -> IpcResult<InboxSyncDto> {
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
    ) -> IpcResult<InboxSyncDto> {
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
                    self.with_workspace(|ws| ws.record_inbox_sync(spec.id, false, Some(&message)));
                emit_inbox_changed(app);
                return Err(err.into());
            }
        };
        if !status.has_session {
            let message = "Sign in with Google to sync Gmail.";
            self.with_workspace(|ws| {
                ws.set_inbox_status(spec.id, STATUS_NEEDS_AUTH, Some(message))
            })?;
            emit_inbox_changed(app);
            return Err(IpcError::new(ErrorCode::Unavailable, message));
        }
        self.with_workspace(|ws| ws.set_inbox_status(spec.id, STATUS_SYNCING, None))?;
        emit_inbox_changed(app);

        let since = inbox_since(30);
        let output =
            match host.list_messages_refresh(&since, None, if refresh { Some(true) } else { None })
            {
                Ok(output) => output,
                Err(err) => {
                    let message = err.to_string();
                    let _ = self
                        .with_workspace(|ws| ws.record_inbox_sync(spec.id, false, Some(&message)));
                    emit_inbox_changed(app);
                    return Err(err.into());
                }
            };

        let (baseline, activity, message_count) = self.with_workspace(|ws| {
            let status = ws.inbox_status(spec.id)?;
            let activity = ws.message_activity(spec.id, &output.messages)?;
            let count = ws.upsert_messages(spec.id, &output.messages)?;
            ws.record_inbox_sync(spec.id, true, None)?;
            Ok((status.last_ok_at.is_none(), activity, count))
        })?;
        emit_inbox_changed(app);
        let fresh = activity.new_unread + activity.updated_unread;
        if !baseline && fresh > 0 {
            emit_inbox_new(app, spec.id, fresh);
        }
        Ok(InboxSyncDto {
            notifications: 0.0,
            messages: message_count as f64,
            synced_at: now_ms() as f64,
        })
    }

    /// One Vklass inbox sync: notifications plus every message page the
    /// connector offers, then a short write transaction.
    fn sync_vklass_inbox(&self, app: &tauri::AppHandle) -> IpcResult<InboxSyncDto> {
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
                    ws.record_inbox_sync(VKLASS_SOURCE_ID, false, Some(&message))
                });
                emit_inbox_changed(app);
                return Err(err.into());
            }
        };
        if !status.configured && !status.has_session {
            let message = "Sign in to Vklass to sync notifications and messages.";
            self.with_workspace(|ws| {
                ws.set_inbox_status(VKLASS_SOURCE_ID, STATUS_NEEDS_AUTH, Some(message))
            })?;
            emit_inbox_changed(app);
            return Err(IpcError::new(ErrorCode::Unavailable, message));
        }
        self.with_workspace(|ws| ws.set_inbox_status(VKLASS_SOURCE_ID, STATUS_SYNCING, None))?;
        emit_inbox_changed(app);

        let since = inbox_since(30);
        let notifications = match self.connectors.vklass.list_notifications(&since) {
            Ok(output) => output,
            Err(err) => {
                let message = err.to_string();
                let _ = self.with_workspace(|ws| {
                    ws.record_inbox_sync(VKLASS_SOURCE_ID, false, Some(&message))
                });
                emit_inbox_changed(app);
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
                        ws.record_inbox_sync(VKLASS_SOURCE_ID, false, Some(&message))
                    });
                    emit_inbox_changed(app);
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
            ws.record_inbox_sync(VKLASS_SOURCE_ID, true, None)?;
            Ok(message_count)
        })?;
        emit_inbox_changed(app);
        Ok(InboxSyncDto {
            notifications: notification_count as f64,
            messages: message_count as f64,
            synced_at: now_ms() as f64,
        })
    }

    /// Run `f` against the unlocked workspace, or fail with `Locked`.
    fn with_workspace<T>(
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
        self.session.with(|ws| {
            paths
                .iter()
                .filter(|path| path.is_dir())
                .filter(|path| ws.add_project(path).is_ok())
                .count()
        })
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
pub struct SourceDto {
    pub id: String,
    pub name: String,
    pub status: String,
    pub status_message: Option<String>,
    /// Unix milliseconds.
    pub last_sync_at: Option<f64>,
    /// Unix milliseconds.
    pub last_ok_at: Option<f64>,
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

#[derive(Debug, Serialize, Type)]
pub struct SyncDto {
    pub events: f64,
    pub covered_from: String,
    pub covered_to: String,
    /// Unix milliseconds.
    pub synced_at: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct InboxStatusDto {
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
pub struct InboxSyncDto {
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
        }
    }
}

impl From<InboxStatus> for InboxStatusDto {
    fn from(status: InboxStatus) -> Self {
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

impl From<InboxNotification> for NotificationDto {
    fn from(notification: InboxNotification) -> Self {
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

impl From<InboxMessage> for MessageDto {
    fn from(message: InboxMessage) -> Self {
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
}

impl From<BackupInfo> for BackupDto {
    fn from(b: BackupInfo) -> Self {
        Self {
            name: b.name,
            created_at: b.created_at as f64,
            size_bytes: b.size_bytes as f64,
        }
    }
}

/// Backups on this device, newest first. Works while locked, so a backup can
/// be restored from the unlock screen; it reveals only dates and sizes.
#[tauri::command]
#[specta::specta]
pub async fn backup_list(state: State<'_, AppState>) -> IpcResult<Vec<BackupDto>> {
    Ok(domain::list_backups(&state.data_dir)?
        .into_iter()
        .map(BackupDto::from)
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn backup_now(state: State<'_, AppState>) -> IpcResult<BackupDto> {
    let dir = state.data_dir.clone();
    state.with_workspace(|ws| Ok(ws.backup(&dir)?.into()))
}

/// Replace the vault with a backup. Only while locked; the files replaced are
/// kept in `backups/replaced-<time>/`.
#[tauri::command]
#[specta::specta]
pub async fn backup_restore(state: State<'_, AppState>, name: String) -> IpcResult<()> {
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
    let dir = state.data_dir.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || domain::restore_backup(&dir, &name)).await;
    state.session.finish(ticket, None);
    match result {
        Ok(restored) => Ok(restored?),
        Err(_) => Err(IpcError::internal()),
    }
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
    state.start_background(app);
    Ok(())
}

/// Drop the workspace: closes the database and zeroes the keys. Also cancels
/// an unlock still in flight. The webview reloads itself afterwards.
#[tauri::command]
#[specta::specta]
pub async fn vault_lock(state: State<'_, AppState>) -> IpcResult<()> {
    state.session.lock();
    // Release the browsers without waiting for a sync that may still be
    // talking to a source. The loops notice the lock on their next check.
    state.connectors.stop_all();
    Ok(())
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
) -> IpcResult<PageDto> {
    state.with_workspace(|_| Ok(()))?;
    let project = project_id.as_deref().map(parse_project_id).transpose()?;
    state.with_workspace(|ws| Ok(ws.create_page(&title, project)?.into()))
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
    state.with_workspace(|ws| {
        Ok(ws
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
    state.with_workspace(|ws| Ok(Some(ws.add_project(&folder)?.into())))
}

async fn pick_folder(app: tauri::AppHandle) -> IpcResult<Option<PathBuf>> {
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
    state.with_workspace(|ws| ws.remove_project(id))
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
    state.with_workspace(|ws| {
        Ok(ws
            .project_entries(id, &rel_dir)?
            .into_iter()
            .map(FileEntryDto::from)
            .collect())
    })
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
        state
            .connectors
            .vklass
            .set_credentials(&username, &password)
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
pub async fn vklass_sign_out(
    app: tauri::AppHandle,
    remove_credentials: bool,
) -> IpcResult<ConnectorStatusDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !state.session.is_unlocked() {
            return Err(IpcError::locked());
        }
        state
            .connectors
            .vklass
            .sign_out(remove_credentials)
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
pub async fn inbox_status(
    state: State<'_, AppState>,
    source_id: Option<String>,
) -> IpcResult<InboxStatusDto> {
    let source = check_source(source_id.as_deref())?;
    state.with_workspace(|ws| {
        let status = match source {
            Some(source) => ws.inbox_status(source)?,
            None => ws.inbox_status_all()?,
        };
        Ok(status.into())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn inbox_unread_total(state: State<'_, AppState>) -> IpcResult<f64> {
    state.with_workspace(|ws| Ok(ws.inbox_unread_total()? as f64))
}

#[tauri::command]
#[specta::specta]
pub async fn inbox_notifications(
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
pub async fn inbox_messages(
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
pub async fn inbox_sync_source(
    app: tauri::AppHandle,
    source_id: String,
) -> IpcResult<InboxSyncDto> {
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
        state.sync_inbox_source(&app, source)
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
pub async fn inbox_sync_now(app: tauri::AppHandle) -> IpcResult<InboxSyncDto> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.sync_inbox_source(&app, VKLASS_SOURCE_ID)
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
pub async fn inbox_mark_notification_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_notification_seen(&id))?;
    emit_inbox_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn inbox_mark_message_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_message_seen(&id))?;
    emit_inbox_changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn inbox_mark_all_seen(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> IpcResult<()> {
    state.with_workspace(|ws| ws.mark_all_inbox_seen())?;
    emit_inbox_changed(&app);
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

fn emit_inbox_changed(app: &tauri::AppHandle) {
    let _ = app.emit("inbox://changed", ());
}

fn emit_inbox_new(app: &tauri::AppHandle, source: &str, count: usize) {
    let _ = app.emit(
        "inbox://new",
        serde_json::json!({ "source": source, "count": count }),
    );
}

fn wait_while_unlocked(state: &AppState, duration: Duration) -> bool {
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
        let state = AppState::new(PathBuf::from("/nonexistent"), Connectors::unavailable());
        let err = state.with_workspace(|ws| ws.list_pages()).unwrap_err();
        assert_eq!(err.code, ErrorCode::Locked);
        assert!(matches!(
            vault_status_of(&state).unwrap(),
            VaultStatus::NoVault
        ));
    }

    #[test]
    fn error_codes_are_stable_strings() {
        let json = serde_json::to_string(&IpcError::locked()).unwrap();
        assert_eq!(json, r#"{"code":"locked","message":"the vault is locked"}"#);
        let wrong = IpcError::from(horus_core::Error::WrongPassphrase);
        assert_eq!(wrong.code, ErrorCode::WrongPassphrase);
    }
}
