//! Commands for the hardened vault: the auto-lock choices, the system lock
//! status, the second backup folder, and the passphrase meter.
//!
//! The webview sends minutes, a boolean and a passphrase; it never sends a
//! path. The folder for the second backup destination comes from the system's
//! own dialog, through Rust.

use std::time::Instant;

use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use specta::Type;
use tauri::State;

use horus_core::domain;
use horus_core::vault::{self, PassphraseStrength};

use crate::commands::{AppState, IpcResult};
use crate::error::{ErrorCode, IpcError};
use crate::hardening::{idle::AUTO_LOCK_CHOICES, BackupReport};

#[derive(Debug, Clone, Serialize, Type)]
pub struct BackupStatusDto {
    pub name: String,
    /// Unix milliseconds.
    pub created_at: f64,
    pub size_bytes: f64,
    /// `null` while the check is still running, then true or false.
    pub verified: Option<bool>,
    /// What the check found, when it failed.
    pub failure: Option<String>,
    /// Why the copy to the second folder failed, if it did.
    pub second_folder_error: Option<String>,
}

impl From<BackupReport> for BackupStatusDto {
    fn from(report: BackupReport) -> Self {
        Self {
            name: report.name,
            created_at: report.created_at as f64,
            size_bytes: report.size_bytes as f64,
            verified: report.verified,
            failure: report.failure,
            second_folder_error: report.second_folder_error,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct HardeningStatusDto {
    /// Minutes of inactivity before locking; 0 means never.
    pub auto_lock_minutes: u32,
    /// Lock on sleep and screen lock. On by default.
    pub lock_on_sleep: bool,
    /// Whether this system has lock events at all (Linux does; Windows and
    /// macOS say "not supported yet").
    pub system_lock_supported: bool,
    /// Whether the listeners are actually receiving events right now.
    pub system_lock_available: bool,
    /// The chosen second folder, if any.
    pub second_folder: Option<String>,
    /// Why the second folder could not be reached at the last attempt.
    pub second_folder_error: Option<String>,
    /// The newest backup and whether it has been verified.
    pub newest_backup: Option<BackupStatusDto>,
    /// Whether closing the window hides it to the tray instead. Off by default.
    pub close_to_tray: bool,
}

fn status_of(state: &AppState) -> HardeningStatusDto {
    let settings = state.hardening_settings();
    let newest = state
        .newest_backup_report()
        .or_else(|| newest_backup_from_disk(state));
    HardeningStatusDto {
        auto_lock_minutes: settings.auto_lock_minutes,
        lock_on_sleep: settings.lock_on_sleep,
        system_lock_supported: crate::hardening::lock_events::SUPPORTED,
        system_lock_available: state.system_lock_available(),
        second_folder_error: state.second_folder_error(),
        second_folder: settings
            .second_folder
            .map(|folder| folder.to_string_lossy().into_owned()),
        newest_backup: newest.map(BackupStatusDto::from),
        close_to_tray: settings.close_to_tray,
    }
}

/// Before the first reconciliation of a session, read the newest backup and its
/// manifest straight from disk.
fn newest_backup_from_disk(state: &AppState) -> Option<BackupReport> {
    let data_dir = state.data_dir();
    let newest = domain::list_backups(data_dir).ok()?.into_iter().next()?;
    let manifest = domain::read_manifest(&data_dir.join(domain::BACKUP_DIR), &newest.name)
        .ok()
        .flatten();
    Some(BackupReport {
        name: newest.name,
        created_at: newest.created_at,
        size_bytes: newest.size_bytes,
        verified: manifest.as_ref().and_then(|manifest| manifest.ok),
        failure: manifest.and_then(|manifest| manifest.failure),
        second_folder_error: state.second_folder_error(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn hardening_status(state: State<'_, AppState>) -> IpcResult<HardeningStatusDto> {
    Ok(status_of(&state))
}

/// Change the idle limit. The choices are the ones the panel offers; anything
/// else is refused rather than silently replaced.
#[tauri::command]
#[specta::specta]
pub async fn hardening_set_auto_lock(
    state: State<'_, AppState>,
    minutes: u32,
) -> IpcResult<HardeningStatusDto> {
    if !AUTO_LOCK_CHOICES.contains(&minutes) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "that is not an auto-lock choice",
        ));
    }
    let mut settings = state.hardening_settings();
    settings.auto_lock_minutes = minutes;
    state.store_hardening_settings(settings)?;
    state
        .hardening
        .idle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .set_minutes(minutes, Instant::now());
    Ok(status_of(&state))
}

/// Turn locking on sleep and screen lock on or off.
#[tauri::command]
#[specta::specta]
pub async fn hardening_set_lock_on_sleep(
    state: State<'_, AppState>,
    enabled: bool,
) -> IpcResult<HardeningStatusDto> {
    let mut settings = state.hardening_settings();
    settings.lock_on_sleep = enabled;
    state.store_hardening_settings(settings)?;
    Ok(status_of(&state))
}

/// A throttled activity ping from the webview. Door requests and background
/// jobs never send one, so they cannot keep the vault open.
#[tauri::command]
#[specta::specta]
pub async fn hardening_activity_ping(state: State<'_, AppState>) -> IpcResult<()> {
    state.hardening_activity_ping(Instant::now());
    Ok(())
}

/// Whether browser connectors are switched on. The choice lives in the vault's
/// settings table, so a locked app has nothing to report.
#[tauri::command]
#[specta::specta]
pub async fn experimental_get(state: State<'_, AppState>) -> IpcResult<bool> {
    state.with_workspace(|_| Ok(()))?;
    Ok(state.experimental_connectors_enabled())
}

/// Whether closing the window hides it to the tray instead. The choice lives
/// in the vault's settings table with the other preferences, so only an
/// unlocked app can change it.
#[tauri::command]
#[specta::specta]
pub async fn hardening_set_close_to_tray(
    state: State<'_, AppState>,
    enabled: bool,
) -> IpcResult<HardeningStatusDto> {
    let mut settings = state.hardening_settings();
    settings.close_to_tray = enabled;
    state.store_hardening_settings(settings)?;
    Ok(status_of(&state))
}

/// Turn browser connectors on or off. Turning them off also stops the running
/// processes at once; turning them on starts the background syncs.
#[tauri::command]
#[specta::specta]
pub async fn experimental_set(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> IpcResult<()> {
    let mut settings = state.hardening_settings();
    settings.experimental_connectors = enabled;
    // Only an unlocked vault can keep the choice, so this refuses while locked.
    state.store_hardening_settings(settings)?;
    state.connectors.set_enabled(enabled);
    if enabled {
        // The sign-in from Keys and the poll loops only start once the switch
        // is on, so turning it on mid-session behaves like a fresh unlock.
        state.start_background(app);
    }
    Ok(())
}

/// The page finished its savers (or gave up) for an automatic lock. This only
/// answers the pending request; it never locks or unlocks by itself, and a
/// late answer finds nothing to signal.
#[tauri::command]
#[specta::specta]
pub async fn lock_save_done(state: State<'_, AppState>) -> IpcResult<()> {
    state.acknowledge_lock_save();
    Ok(())
}

/// Choose the second backup folder with the system dialog. The webview never
/// sends a path. Returns null if the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn backup_second_folder_pick(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> IpcResult<Option<HardeningStatusDto>> {
    state.with_workspace(|_| Ok(()))?;
    let Some(folder) = crate::commands::pick_folder(app.clone()).await? else {
        return Ok(None);
    };
    if !folder.is_dir() {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "that is not a folder",
        ));
    }
    let mut settings = state.hardening_settings();
    settings.second_folder = Some(folder);
    state.store_hardening_settings(settings)?;
    state
        .hardening
        .backup
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .second_folder_error = None;
    // Try the newest backup in the new folder at once, so the panel can show
    // whether it works rather than waiting for tomorrow's backup.
    let data_dir = state.data_dir().to_path_buf();
    if let Some(newest) = domain::list_backups(&data_dir)?.into_iter().next() {
        crate::hardening::reconcile_backup(&app, newest, state.hardening_settings().second_folder);
    }
    Ok(Some(status_of(&state)))
}

/// Forget the second folder. Backups stay where they are: this only stops the
/// copies.
#[tauri::command]
#[specta::specta]
pub async fn backup_second_folder_clear(
    state: State<'_, AppState>,
) -> IpcResult<HardeningStatusDto> {
    let mut settings = state.hardening_settings();
    settings.second_folder = None;
    state.store_hardening_settings(settings)?;
    state
        .hardening
        .backup
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .second_folder_error = None;
    Ok(status_of(&state))
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct PassphraseStrengthDto {
    /// 1 (very weak) to 4 (strong). Advice only; the minimum length is the rule.
    pub level: u8,
    pub label: String,
    /// One calm line, never the passphrase itself.
    pub hint: String,
    pub warning: Option<String>,
    pub suggestions: Vec<String>,
}

impl From<PassphraseStrength> for PassphraseStrengthDto {
    fn from(strength: PassphraseStrength) -> Self {
        Self {
            level: strength.level,
            label: strength.label,
            hint: strength.hint,
            warning: strength.warning,
            suggestions: strength.suggestions,
        }
    }
}

fn strength_of(passphrase: String) -> PassphraseStrengthDto {
    // The passphrase is zeroed when this scope ends and is never logged,
    // stored, or sent back in the answer.
    let passphrase = SecretString::from(passphrase);
    vault::passphrase_strength(passphrase.expose_secret()).into()
}

/// Estimate a passphrase's strength. Works while locked: the create-vault form
/// needs it before there is an open vault.
#[tauri::command]
#[specta::specta]
pub async fn passphrase_strength(passphrase: String) -> IpcResult<PassphraseStrengthDto> {
    Ok(strength_of(passphrase))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use horus_core::domain::{list_backups, Workspace};
    use horus_core::door::{apps, scopes, AppScopes};
    use horus_core::vault::KdfParams;
    use secrecy::SecretString;

    use crate::hardening;
    use crate::hardening::lock_events::{FakeLockSource, LockEventSource, LockReason};

    const PASS: &str = "correct horse battery";

    fn unlocked_state(dir: &std::path::Path) -> AppState {
        let state = AppState::new(
            dir.to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        let workspace = Workspace::create_with_params(
            dir,
            &SecretString::from(PASS.to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        let (_, ticket) = state.session().begin().unwrap();
        assert!(state.session().finish(ticket.unwrap(), Some(workspace)));
        state.hardening_on_unlocked();
        state
    }

    /// Pair an app that may read Life and Projects, and mirror it so the door
    /// can authenticate it while locked.
    fn pair_life_and_projects(state: &AppState) -> String {
        state
            .door_workspace(|ws| {
                let scopes = AppScopes {
                    sections: std::collections::BTreeSet::from([
                        scopes::LIFE_READ.to_owned(),
                        scopes::PROJECTS_READ.to_owned(),
                    ]),
                    ..Default::default()
                };
                let (app, token) = apps::create(ws.store().conn(), "Agent", scopes, false, 1)?;
                state.mirror_app(ws, &app)?;
                Ok(token)
            })
            .unwrap()
    }

    /// A fake page for the save handshake. It records whether the lock ran
    /// after the ack, and how many times the page was asked.
    #[derive(Clone)]
    struct FakeWebview {
        mode: FakeMode,
        calls: Arc<AtomicUsize>,
        saved: Arc<AtomicBool>,
    }

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ack,
        Silent,
    }

    impl FakeWebview {
        fn ack() -> Self {
            Self {
                mode: FakeMode::Ack,
                calls: Arc::new(AtomicUsize::new(0)),
                saved: Arc::new(AtomicBool::new(false)),
            }
        }

        fn silent() -> Self {
            Self {
                mode: FakeMode::Silent,
                calls: Arc::new(AtomicUsize::new(0)),
                saved: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    impl hardening::LockWebview for FakeWebview {
        fn request_save(&self, state: &AppState, timeout: Duration) -> bool {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match self.mode {
                FakeMode::Ack => {
                    self.saved.store(true, Ordering::SeqCst);
                    // The real page answers through `lock_save_done`.
                    state.acknowledge_lock_save();
                    state.wait_lock_save(timeout)
                }
                FakeMode::Silent => {
                    std::thread::sleep(timeout);
                    false
                }
            }
        }
    }

    #[cfg(unix)]
    fn wait_for_door(path: &std::path::Path) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !path.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(path.exists(), "the door starts: {}", path.display());
    }

    /// One request over the socket (the MCP helper's transport), answered as
    /// JSON.
    #[cfg(unix)]
    fn socket_call(
        socket: &std::path::Path,
        token: &str,
        tool: &str,
        input: &str,
    ) -> serde_json::Value {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;

        let mut stream = UnixStream::connect(socket).unwrap();
        writeln!(
            stream,
            r#"{{"token":"{token}","op":"tools/call","tool":"{tool}","input":{input}}}"#
        )
        .unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(line.trim()).expect("a JSON answer")
    }

    /// One request over the local HTTP API. Returns the whole response text.
    #[cfg(unix)]
    fn http_call(port: u16, token: &str, tool: &str, body: &str) -> String {
        use std::io::{Read, Write};
        use std::net::TcpStream;

        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let request = format!(
            "POST /v1/tools/{tool} HTTP/1.1\r\nHost: 127.0.0.1\r\n\
             Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn every_trigger_runs_the_shared_lock_path() {
        // The fake source emits the same events the real D-Bus listeners do;
        // each one must end in `lock_local_state`, the teardown `vault_lock`
        // runs.
        for reason in [LockReason::Sleep, LockReason::ScreenLock, LockReason::Idle] {
            let dir = tempfile::tempdir().unwrap();
            let state = Arc::new(unlocked_state(dir.path()));
            state
                .with_workspace(|ws| {
                    ws.create_page("Chem", None, None)?;
                    Ok(())
                })
                .unwrap();

            let source = FakeLockSource::new();
            let webview = FakeWebview::ack();
            let forced = Arc::new(AtomicUsize::new(0));
            let counter = forced.clone();
            let callback_state = state.clone();
            source
                .start(Arc::new(move |reason| {
                    hardening::run_trigger(
                        &callback_state,
                        reason,
                        &webview,
                        Duration::from_millis(100),
                        |_| {
                            counter.fetch_add(1, Ordering::SeqCst);
                            callback_state.lock_local_state();
                        },
                    );
                }))
                .unwrap();
            source.emit(reason);
            assert_eq!(forced.load(Ordering::SeqCst), 1, "{reason:?}");
            assert!(!state.is_unlocked(), "{reason:?} must lock");
        }
    }

    #[test]
    fn an_ack_locks_only_after_the_page_saved() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let webview = FakeWebview::ack();
        let saved = webview.saved.clone();
        let locks = Arc::new(AtomicUsize::new(0));
        let counter = locks.clone();
        let accepted = hardening::run_trigger(
            &state,
            LockReason::Idle,
            &webview,
            Duration::from_millis(200),
            |_| {
                assert!(
                    saved.load(Ordering::SeqCst),
                    "the lock must run after the page answered"
                );
                counter.fetch_add(1, Ordering::SeqCst);
                state.lock_local_state();
            },
        );
        assert!(accepted);
        assert!(!state.is_unlocked());
        assert_eq!(locks.load(Ordering::SeqCst), 1);
        assert_eq!(webview.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_silent_page_locks_after_the_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let webview = FakeWebview::silent();
        let locks = Arc::new(AtomicUsize::new(0));
        let counter = locks.clone();
        let started = Instant::now();
        let accepted = hardening::run_trigger(
            &state,
            LockReason::Idle,
            &webview,
            Duration::from_millis(60),
            |waited| {
                assert!(
                    waited >= Duration::from_millis(55),
                    "the trigger waited {waited:?}"
                );
                counter.fetch_add(1, Ordering::SeqCst);
                state.lock_local_state();
            },
        );
        assert!(accepted);
        assert!(started.elapsed() >= Duration::from_millis(55));
        assert!(!state.is_unlocked());
        assert_eq!(locks.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_ack_handler_neither_unlocks_nor_locks_twice() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());

        // A stray answer with no pending trigger does nothing.
        state.acknowledge_lock_save();
        assert!(state.is_unlocked(), "a stray ack must not lock");

        let locks = Arc::new(AtomicUsize::new(0));
        let counter = locks.clone();
        let accepted = hardening::run_trigger(
            &state,
            LockReason::Idle,
            &FakeWebview::ack(),
            Duration::from_millis(100),
            |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                state.lock_local_state();
            },
        );
        assert!(accepted);
        assert!(!state.is_unlocked());
        // A second and third answer change nothing.
        state.acknowledge_lock_save();
        state.acknowledge_lock_save();
        assert_eq!(locks.load(Ordering::SeqCst), 1);
        assert!(!state.is_unlocked());
    }

    #[test]
    fn a_second_trigger_during_the_save_wait_does_not_double_lock() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(unlocked_state(dir.path()));
        let locks = Arc::new(AtomicUsize::new(0));

        let first_webview = FakeWebview::silent();
        let first_state = state.clone();
        let first_locks = locks.clone();
        let handle = std::thread::spawn(move || {
            hardening::run_trigger(
                &first_state,
                LockReason::Idle,
                &first_webview,
                Duration::from_millis(120),
                |_| {
                    first_locks.fetch_add(1, Ordering::SeqCst);
                    first_state.lock_local_state();
                },
            )
        });

        std::thread::sleep(Duration::from_millis(20));
        let second_webview = FakeWebview::ack();
        let second_locks = locks.clone();
        let accepted = hardening::run_trigger(
            &state,
            LockReason::Sleep,
            &second_webview,
            Duration::from_millis(120),
            |_| {
                second_locks.fetch_add(1, Ordering::SeqCst);
                state.lock_local_state();
            },
        );
        assert!(!accepted, "the second trigger is dropped");
        assert_eq!(
            second_webview.calls.load(Ordering::SeqCst),
            0,
            "the second trigger never reaches the page"
        );
        assert!(handle.join().unwrap());
        assert_eq!(locks.load(Ordering::SeqCst), 1);
        assert!(!state.is_unlocked());
    }

    #[test]
    fn the_save_wait_fits_inside_the_sleep_inhibitor() {
        assert_eq!(hardening::LOCK_SAVE_WAIT, Duration::from_millis(1500));
        assert!(hardening::LOCK_SAVE_WAIT < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn a_sleep_event_cuts_off_every_non_projects_capability() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(unlocked_state(dir.path()));
        state
            .with_workspace(|ws| {
                ws.create_page("Chem", None, None)?;
                Ok(())
            })
            .unwrap();
        let code = tempfile::tempdir().unwrap();
        state
            .with_projects(|store| store.add_project(code.path()).map(|_| ()))
            .unwrap();
        let token = pair_life_and_projects(&state);
        state.sync_door_transports();
        let (socket, port_file) = crate::door_server::paths(dir.path());
        wait_for_door(&socket);
        wait_for_door(&port_file);
        let port: u16 = std::fs::read_to_string(&port_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        let source = FakeLockSource::new();
        let webview = FakeWebview::ack();
        let callback_state = state.clone();
        source
            .start(Arc::new(move |reason| {
                hardening::run_trigger(
                    &callback_state,
                    reason,
                    &webview,
                    Duration::from_millis(100),
                    |_| callback_state.lock_local_state(),
                );
            }))
            .unwrap();
        source.emit(LockReason::Sleep);
        assert!(!state.is_unlocked());

        // MCP socket: a Life tool refuses, a Projects tool still answers.
        let answer = socket_call(&socket, &token, "search", r#"{"query":"x"}"#);
        assert_eq!(answer["error"]["code"], "locked", "{answer}");
        let answer = socket_call(&socket, &token, "list_projects", "{}");
        assert_eq!(answer["ok"], true, "{answer}");
        assert!(answer["result"].is_array(), "{answer}");

        // The local HTTP API: the same two answers through the same checks.
        let life = http_call(port, &token, "search", r#"{"query":"x"}"#);
        assert!(life.contains("\"code\":\"locked\""), "{life}");
        let projects = http_call(port, &token, "list_projects", "{}");
        let body = projects.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: serde_json::Value = serde_json::from_str(body.trim()).expect("a JSON body");
        assert!(value.is_array(), "{projects}");

        state.stop_door_transports();
    }

    #[cfg(unix)]
    #[test]
    fn a_paired_app_request_does_not_count_as_activity() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(unlocked_state(dir.path()));
        state
            .with_workspace(|ws| {
                ws.create_page("Chem", None, None)?;
                Ok(())
            })
            .unwrap();
        let token = pair_life_and_projects(&state);
        state.sync_door_transports();
        let (socket, port_file) = crate::door_server::paths(dir.path());
        wait_for_door(&socket);
        wait_for_door(&port_file);
        let port: u16 = std::fs::read_to_string(&port_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        let before = state
            .hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last_activity();
        let answer = socket_call(&socket, &token, "search", r#"{"query":"x"}"#);
        assert_eq!(answer["ok"], true, "{answer}");
        let _ = http_call(port, &token, "search", r#"{"query":"x"}"#);
        let after = state
            .hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last_activity();
        assert_eq!(
            before, after,
            "a request from a paired app must not defer the idle timer"
        );
        state.stop_door_transports();
    }

    #[test]
    fn the_auto_lock_choices_persist_in_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let mut settings = state.hardening_settings();
        assert_eq!(settings.auto_lock_minutes, 15);
        assert!(settings.lock_on_sleep);
        assert!(settings.second_folder.is_none());

        settings.auto_lock_minutes = 30;
        settings.lock_on_sleep = false;
        settings.second_folder = Some(dir.path().join("second"));
        state.store_hardening_settings(settings.clone()).unwrap();
        drop(state);

        // A fresh AppState over the same vault reads them back.
        let reopened = AppState::new(
            dir.path().to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        let unlocked = Workspace::open(
            vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap(),
        )
        .unwrap();
        let (_, ticket) = reopened.session().begin().unwrap();
        reopened.session().finish(ticket.unwrap(), Some(unlocked));
        reopened.hardening_on_unlocked();
        assert_eq!(reopened.hardening_settings(), settings);

        // A nonsense value in the settings table falls back to the default
        // rather than sticking.
        reopened
            .with_workspace(|ws| ws.set_setting("hardening.auto_lock_minutes", "7"))
            .unwrap();
        reopened.hardening_on_unlocked();
        assert_eq!(reopened.hardening_settings().auto_lock_minutes, 15);
    }

    #[test]
    fn the_experimental_switch_defaults_off_and_survives_a_lock() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        assert!(!state.hardening_settings().experimental_connectors);
        assert!(!state.connectors.is_enabled(), "a fresh vault starts off");

        let mut settings = state.hardening_settings();
        settings.experimental_connectors = true;
        state.store_hardening_settings(settings).unwrap();
        state.hardening_on_unlocked();
        assert!(state.connectors.is_enabled());
        drop(state);

        // A cold start reads the choice back before the background loops
        // resume, so the switch survives lock and unlock.
        let reopened = AppState::new(
            dir.path().to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        let unlocked = Workspace::open(
            vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap(),
        )
        .unwrap();
        let (_, ticket) = reopened.session().begin().unwrap();
        reopened.session().finish(ticket.unwrap(), Some(unlocked));
        reopened.hardening_on_unlocked();
        assert!(reopened.experimental_connectors_enabled());
        assert!(reopened.connectors.is_enabled());
    }

    #[test]
    fn close_to_tray_defaults_off_and_survives_a_lock() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        assert!(!state.hardening_settings().close_to_tray);
        assert_eq!(
            crate::close_outcome(state.close_to_tray_enabled()),
            crate::CloseOutcome::CloseWindow,
            "without the switch a close destroys the window as before"
        );

        let mut settings = state.hardening_settings();
        settings.close_to_tray = true;
        state.store_hardening_settings(settings.clone()).unwrap();
        assert!(state.close_to_tray_enabled());
        assert_eq!(
            crate::close_outcome(state.close_to_tray_enabled()),
            crate::CloseOutcome::HideToTray,
            "with the switch a close only hides the window"
        );
        drop(state);

        // A cold start reads the choice back from the vault's settings table.
        let reopened = AppState::new(
            dir.path().to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        let unlocked = Workspace::open(
            vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap(),
        )
        .unwrap();
        let (_, ticket) = reopened.session().begin().unwrap();
        reopened.session().finish(ticket.unwrap(), Some(unlocked));
        reopened.hardening_on_unlocked();
        assert_eq!(reopened.hardening_settings(), settings);
        assert!(reopened.close_to_tray_enabled());

        // Turning it off again is stored the same way, so a "1" never sticks.
        let mut settings = reopened.hardening_settings();
        settings.close_to_tray = false;
        reopened.store_hardening_settings(settings).unwrap();
        reopened.hardening_on_unlocked();
        assert!(!reopened.hardening_settings().close_to_tray);
        assert_eq!(
            reopened
                .with_workspace(|ws| {
                    Ok::<_, horus_core::Error>(
                        ws.setting(crate::hardening::SETTING_CLOSE_TO_TRAY)
                            .unwrap()
                            .unwrap(),
                    )
                })
                .unwrap(),
            "0"
        );
    }

    #[test]
    fn a_locked_app_still_knows_the_second_folder() {
        let dir = tempfile::tempdir().unwrap();
        let second = dir.path().join("second drive");
        std::fs::create_dir_all(&second).unwrap();
        crate::hardening::write_second_folder_hint(dir.path(), Some(&second)).unwrap();
        assert_eq!(
            crate::hardening::read_second_folder_hint(dir.path()),
            Some(second.clone())
        );
        // A cold, still-locked AppState reads the hint: the unlock screen can
        // list and restore from that folder.
        let state = AppState::new(
            dir.path().to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        assert_eq!(state.hardening_settings().second_folder, Some(second));
        crate::hardening::write_second_folder_hint(dir.path(), None).unwrap();
        assert_eq!(crate::hardening::read_second_folder_hint(dir.path()), None);
    }

    #[test]
    fn the_passphrase_meter_levels_up_and_never_echoes_the_input() {
        let weak = strength_of("password".to_owned());
        assert_eq!(weak.level, 1);
        assert!(!weak.hint.is_empty());
        let strong = strength_of("correct horse battery staple".to_owned());
        assert!(strong.level >= 3, "{strong:?}");
        let json = serde_json::to_string(&strong).unwrap();
        assert!(!json.contains("correct horse battery staple"), "{json}");
        assert!(!json.contains("password"));
    }

    #[test]
    fn the_status_maps_an_empty_vault_without_a_backup() {
        assert!(AUTO_LOCK_CHOICES.contains(&15));
        assert!(!AUTO_LOCK_CHOICES.contains(&7));
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(dir.path());
        let status = status_of(&state);
        assert_eq!(status.auto_lock_minutes, 15);
        assert!(status.newest_backup.is_none());
        assert!(list_backups(dir.path()).unwrap().is_empty());
    }
}
