//! Vault hardening: the idle timer, the system lock events, and the second
//! backup destination with its verification.
//!
//! One rule ties the first two together: every automatic lock runs the same
//! teardown as the owner's Lock button (`crate::commands::lock_vault`). This
//! module only decides *when*.

pub mod idle;
pub mod lock_events;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use horus_core::domain::{self, BackupInfo, VerificationManifest, VERIFY_STEP_BUDGET};
use tauri::Manager;

use crate::commands::{AppState, IpcResult};
use horus_core::domain::Workspace;
use idle::{IdleTracker, AUTO_LOCK_CHOICES, AUTO_LOCK_DEFAULT};
use lock_events::{LockCallback, LockEventSource, LockReason};

pub const SETTING_AUTO_LOCK: &str = "hardening.auto_lock_minutes";
pub const SETTING_LOCK_ON_SLEEP: &str = "hardening.lock_on_sleep";
pub const SETTING_SECOND_FOLDER: &str = "hardening.backup_second_folder";
/// The "Experimental connectors" switch. Off until the owner turns it on, and
/// kept in the vault, so a locked app cannot read it.
pub const SETTING_EXPERIMENTAL_CONNECTORS: &str = "experimental.connectors";
/// The "Close to tray" switch. Off until the owner turns it on, and kept in
/// the vault with the other preferences.
pub const SETTING_CLOSE_TO_TRAY: &str = "hardening.close_to_tray";
/// A plain, non-secret copy of the second folder's path. The unlock screen may
/// need to restore from it while the vault is still locked, so the path is
/// kept where it can be read without the passphrase. The vault settings remain
/// the source of truth.
pub const SECOND_FOLDER_HINT: &str = "second-backup-folder";

/// Read the plain hint that lets a locked app list the second folder's
/// backups. A missing or unreadable file simply means no second folder.
pub fn read_second_folder_hint(data_dir: &std::path::Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(data_dir.join(SECOND_FOLDER_HINT)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// Keep the plain hint in step with the vault setting. Failure is not an
/// error: the vault setting is what matters, and the next save retries.
pub fn write_second_folder_hint(
    data_dir: &std::path::Path,
    folder: Option<&std::path::Path>,
) -> std::io::Result<()> {
    let path = data_dir.join(SECOND_FOLDER_HINT);
    match folder {
        Some(folder) => {
            std::fs::write(&path, folder.to_string_lossy().as_bytes())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
            Ok(())
        }
        None => match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    }
}

/// How often the idle monitor looks at the clock.
const IDLE_TICK: Duration = Duration::from_millis(500);
/// A sleep event may hold the machine back for this long while the lock runs.
const SLEEP_LOCK_WAIT: Duration = Duration::from_secs(2);
/// How long an automatic trigger waits for the page to save before locking
/// anyway. Shorter than the sleep inhibitor, so the lock still fits inside it.
pub const LOCK_SAVE_WAIT: Duration = Duration::from_millis(1500);
/// The event that asks the webview to save. It answers with `lock_save_done`.
pub const LOCK_PENDING_EVENT: &str = "horus-lock-pending";

/// One pending save acknowledgement. The trigger opens it, the webview's
/// `lock_save_done` closes it, and a late acknowledgement finds nothing to
/// signal (so it can neither unlock nor lock a second time).
#[derive(Default)]
pub struct SaveGate {
    inner: Mutex<SaveGateInner>,
}

#[derive(Default)]
struct SaveGateInner {
    sender: Option<std::sync::mpsc::Sender<()>>,
    receiver: Option<std::sync::mpsc::Receiver<()>>,
}

impl SaveGate {
    fn open(&self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.sender = Some(sender);
        inner.receiver = Some(receiver);
    }

    fn acknowledge(&self) {
        let sender = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .sender
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(());
        }
    }

    /// Wait for the acknowledgement. The receiver is taken, so only the first
    /// waiter can consume it.
    fn wait(&self, timeout: Duration) -> bool {
        let receiver = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .receiver
            .take();
        match receiver {
            Some(receiver) => receiver.recv_timeout(timeout).is_ok(),
            None => false,
        }
    }

    fn close(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.sender = None;
        inner.receiver = None;
    }
}

/// A webview that can be asked to save before an automatic lock. The real one
/// emits an event and waits for `lock_save_done`; a test uses a fake.
pub trait LockWebview: Send + Sync {
    /// Ask the page to run its savers. True when it acknowledged in time.
    fn request_save(&self, state: &AppState, timeout: Duration) -> bool;
}

/// The production webview: emit, then wait for the acknowledgement command.
pub struct AppWebview {
    app: tauri::AppHandle,
}

impl AppWebview {
    pub fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

impl LockWebview for AppWebview {
    fn request_save(&self, state: &AppState, timeout: Duration) -> bool {
        use tauri::Emitter;
        if self.app.emit(LOCK_PENDING_EVENT, ()).is_err() {
            return false;
        }
        state.wait_lock_save(timeout)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardeningSettings {
    pub auto_lock_minutes: u32,
    pub lock_on_sleep: bool,
    pub second_folder: Option<PathBuf>,
    pub experimental_connectors: bool,
    pub close_to_tray: bool,
}

impl Default for HardeningSettings {
    fn default() -> Self {
        Self {
            auto_lock_minutes: AUTO_LOCK_DEFAULT,
            lock_on_sleep: true,
            second_folder: None,
            experimental_connectors: false,
            close_to_tray: false,
        }
    }
}

impl HardeningSettings {
    /// Read the preferences from the vault's `settings` table. Only meaningful
    /// while unlocked, which is when they matter.
    pub fn load(workspace: &Workspace) -> horus_core::Result<Self> {
        let auto_lock_minutes = workspace
            .setting(SETTING_AUTO_LOCK)?
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|minutes| AUTO_LOCK_CHOICES.contains(minutes))
            .unwrap_or(AUTO_LOCK_DEFAULT);
        let lock_on_sleep = workspace
            .setting(SETTING_LOCK_ON_SLEEP)?
            .map(|value| value == "1")
            .unwrap_or(true);
        let second_folder = workspace
            .setting(SETTING_SECOND_FOLDER)?
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        let experimental_connectors = workspace
            .setting(SETTING_EXPERIMENTAL_CONNECTORS)?
            .map(|value| value == "1")
            .unwrap_or(false);
        let close_to_tray = workspace
            .setting(SETTING_CLOSE_TO_TRAY)?
            .map(|value| value == "1")
            .unwrap_or(false);
        Ok(Self {
            auto_lock_minutes,
            lock_on_sleep,
            second_folder,
            experimental_connectors,
            close_to_tray,
        })
    }

    fn save(&self, workspace: &mut Workspace) -> horus_core::Result<()> {
        workspace.set_setting(SETTING_AUTO_LOCK, &self.auto_lock_minutes.to_string())?;
        workspace.set_setting(
            SETTING_LOCK_ON_SLEEP,
            if self.lock_on_sleep { "1" } else { "0" },
        )?;
        workspace.set_setting(
            SETTING_EXPERIMENTAL_CONNECTORS,
            if self.experimental_connectors {
                "1"
            } else {
                "0"
            },
        )?;
        workspace.set_setting(
            SETTING_CLOSE_TO_TRAY,
            if self.close_to_tray { "1" } else { "0" },
        )?;
        match &self.second_folder {
            Some(folder) => {
                workspace.set_setting(SETTING_SECOND_FOLDER, &folder.to_string_lossy())?
            }
            None => workspace.remove_setting(SETTING_SECOND_FOLDER)?,
        }
        Ok(())
    }
}

/// A backup the panel can talk about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReport {
    pub name: String,
    pub created_at: i64,
    pub size_bytes: u64,
    pub verified: Option<bool>,
    pub failure: Option<String>,
    pub second_folder_error: Option<String>,
}

#[derive(Debug, Default)]
pub struct BackupRuntime {
    pub second_folder_error: Option<String>,
    pub last: Option<BackupReport>,
}

/// All the state the hardening threads share.
pub struct Hardening {
    pub settings: Mutex<HardeningSettings>,
    pub idle: Mutex<IdleTracker>,
    /// One automatic lock at a time; a second trigger while one is running is
    /// dropped instead of starting another teardown.
    pub auto_lock_gate: AtomicBool,
    pub system_lock: Mutex<Option<Arc<dyn LockEventSource>>>,
    pub backup: Mutex<BackupRuntime>,
    /// The acknowledgement channel for an automatic lock's save request.
    pub save_gate: SaveGate,
}

impl Hardening {
    pub fn new() -> Self {
        Self {
            settings: Mutex::new(HardeningSettings::default()),
            idle: Mutex::new(IdleTracker::new(AUTO_LOCK_DEFAULT, Instant::now())),
            auto_lock_gate: AtomicBool::new(false),
            system_lock: Mutex::new(None),
            backup: Mutex::new(BackupRuntime::default()),
            save_gate: SaveGate::default(),
        }
    }
}

impl Default for Hardening {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn hardening_settings(&self) -> HardeningSettings {
        self.hardening
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The vault's "Experimental connectors" choice as last read or saved.
    /// Off until an unlock has read it; while locked it is not authoritative.
    pub fn experimental_connectors_enabled(&self) -> bool {
        self.hardening_settings().experimental_connectors
    }

    /// The vault's "Close to tray" choice as last read or saved. Off until an
    /// unlock has read it; while locked it is not authoritative.
    pub fn close_to_tray_enabled(&self) -> bool {
        self.hardening_settings().close_to_tray
    }

    /// Persist the preferences in the vault and in memory. Only while unlocked.
    pub fn store_hardening_settings(&self, settings: HardeningSettings) -> IpcResult<()> {
        self.with_workspace(|workspace| settings.save(workspace))?;
        // The path alone is mirrored where a locked app can read it, so the
        // unlock screen can still list and restore from the second folder.
        let _ = write_second_folder_hint(self.data_dir(), settings.second_folder.as_deref());
        *self
            .hardening
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = settings;
        Ok(())
    }

    /// Called after a create, unlock or recovery: the vault's choices now
    /// apply, and the idle clock starts.
    pub fn hardening_on_unlocked(&self) {
        if let Ok(settings) = self.with_workspace(|workspace| HardeningSettings::load(workspace)) {
            let minutes = settings.auto_lock_minutes;
            let _ = write_second_folder_hint(self.data_dir(), settings.second_folder.as_deref());
            *self
                .hardening
                .settings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = settings;
            self.hardening
                .idle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .set_minutes(minutes, Instant::now());
            // The vault is open, so its "Experimental connectors" choice can be
            // read and applied before the background loops resume.
            self.connectors
                .set_enabled(self.experimental_connectors_enabled());
        }
        self.hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .arm(Instant::now());
        self.hardening.auto_lock_gate.store(false, Ordering::SeqCst);
    }

    /// Called by the one lock path: the timer stops and a later unlock
    /// restarts it.
    pub fn hardening_on_locked(&self) {
        self.hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .disarm();
        self.hardening.auto_lock_gate.store(false, Ordering::SeqCst);
    }

    /// A throttled activity ping from the webview. Nothing else calls this.
    pub fn hardening_activity_ping(&self, now: Instant) {
        self.hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ping(now);
    }

    pub fn idle_should_lock(&self, now: Instant) -> bool {
        self.hardening
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .should_lock(now)
    }

    /// Claim the one automatic lock slot. False when a lock is already running.
    pub fn begin_auto_lock(&self) -> bool {
        self.hardening
            .auto_lock_gate
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// The webview finished its savers (or gave up). A late answer finds no
    /// pending gate and does nothing.
    pub fn acknowledge_lock_save(&self) {
        self.hardening.save_gate.acknowledge();
    }

    /// Wait for the page's acknowledgement, at most `timeout`.
    pub fn wait_lock_save(&self, timeout: Duration) -> bool {
        self.hardening.save_gate.wait(timeout)
    }

    pub fn system_lock_available(&self) -> bool {
        self.hardening
            .system_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|source| source.available())
    }

    /// The newest local backup's report, for the vault panel.
    pub fn newest_backup_report(&self) -> Option<BackupReport> {
        self.hardening
            .backup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last
            .clone()
    }

    pub fn second_folder_error(&self) -> Option<String> {
        self.hardening
            .backup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .second_folder_error
            .clone()
    }
}

/// Start the idle timer and the system lock source. Called once from setup.
pub fn install(app: &tauri::AppHandle) {
    start_idle_monitor(app.clone());

    let source = lock_events::source();
    let callback: LockCallback = {
        let app = app.clone();
        Arc::new(move |reason| lock_from_system(&app, reason))
    };
    {
        let state = app.state::<AppState>();
        *state
            .hardening
            .system_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(source.clone());
    }
    if let Err(error) = source.start(callback) {
        // Silence is the promised behaviour; the vault panel explains it.
        eprintln!("horus: system lock events unavailable: {error}");
    }
}

/// The one decision every automatic trigger goes through. It refuses while
/// locked, honours the sleep/screen-lock choice, claims the one lock slot so
/// two triggers cannot run the teardown at the same time, and first asks the
/// page to save. `lock` is the shared path (`lock_vault` in production, the
/// teardown alone in tests); it receives how long the save request took.
pub fn run_trigger(
    state: &AppState,
    reason: LockReason,
    webview: &dyn LockWebview,
    save_timeout: Duration,
    lock: impl FnOnce(Duration),
) -> bool {
    if !state.is_unlocked() {
        return false;
    }
    if matches!(reason, LockReason::Sleep | LockReason::ScreenLock)
        && !state.hardening_settings().lock_on_sleep
    {
        return false;
    }
    if !state.begin_auto_lock() {
        return false;
    }
    state.hardening.save_gate.open();
    let started = Instant::now();
    let acknowledged = webview.request_save(state, save_timeout);
    let waited = started.elapsed();
    state.hardening.save_gate.close();
    if !acknowledged {
        // A frozen or very busy page cannot save; the security lock must not
        // wait forever, so it goes ahead and the last edits may be lost.
        eprintln!("horus: the window did not answer the save request; locking anyway");
    }
    lock(waited);
    true
}

/// The system asked for a lock (sleep or screen lock). The D-Bus thread may
/// block here, because a sleep inhibitor is held until it returns.
fn lock_from_system(app: &tauri::AppHandle, reason: LockReason) {
    let state = app.state::<AppState>();
    let webview = AppWebview::new(app.clone());
    let handle = app.clone();
    let accepted = run_trigger(&state, reason, &webview, LOCK_SAVE_WAIT, |waited| {
        let (done, wait) = std::sync::mpsc::channel();
        let thread_app = handle.clone();
        std::thread::spawn(move || {
            let _ = done.send(lock_and_reload(&thread_app));
        });
        // The save request already used part of the inhibitor's two seconds;
        // the rest is what is left for the lock itself.
        let budget = SLEEP_LOCK_WAIT.saturating_sub(waited);
        let _ = wait.recv_timeout(budget);
    });
    if accepted {
        eprintln!("horus: locked on {}", reason.as_str());
    }
}

/// The idle monitor. It only reads the monotonic clock; the webview's pings
/// are the only thing that moves the deadline.
fn start_idle_monitor(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(IDLE_TICK);
        let state = app.state::<AppState>();
        if !state.is_unlocked() {
            continue;
        }
        let now = Instant::now();
        if !state.idle_should_lock(now) {
            continue;
        }
        let webview = AppWebview::new(app.clone());
        let _ = run_trigger(&state, LockReason::Idle, &webview, LOCK_SAVE_WAIT, |_| {
            state
                .hardening
                .idle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .disarm();
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let outcome = crate::commands::lock_vault(&handle).await;
                if outcome.is_err() {
                    let state = handle.state::<AppState>();
                    state
                        .hardening
                        .auto_lock_gate
                        .store(false, Ordering::SeqCst);
                    state
                        .hardening
                        .idle
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .arm(Instant::now());
                }
                reload_to_unlock(&handle);
            });
        });
    });
}

/// Run the one lock path and send the window back to the gate.
fn lock_and_reload(app: &tauri::AppHandle) -> bool {
    let outcome = tauri::async_runtime::block_on(crate::commands::lock_vault(app));
    if outcome.is_err() {
        let state = app.state::<AppState>();
        state
            .hardening
            .auto_lock_gate
            .store(false, Ordering::SeqCst);
    }
    reload_to_unlock(app);
    outcome.is_ok()
}

/// A lock from outside the webview discards every decrypted value, so the page
/// must go back to the unlock screen even if the owner was away when it
/// happened. The evaluation is queued and runs when the webview resumes.
pub fn reload_to_unlock(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let _ = app.emit("horus-vault-locked", ());
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval("window.location.reload()");
    }
}

/// After an unlock, catch up the newest backup: copy it to the second folder
/// if one is chosen, and verify it if the check has not finished.
pub fn after_unlock(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let data_dir = state.data_dir().to_path_buf();
    let settings = state.hardening_settings();
    let newest = domain::list_backups(&data_dir)
        .ok()
        .and_then(|backups| backups.into_iter().next());
    if let Some(newest) = newest {
        // Copying to a second disk and checking a large store are slow; keep
        // them off the unlock's own thread.
        let app = app.clone();
        std::thread::spawn(move || reconcile_backup(&app, newest, settings.second_folder));
    }
}

/// Copy one backup to the second folder and start (or resume) its check.
pub fn reconcile_backup(app: &tauri::AppHandle, backup: BackupInfo, second: Option<PathBuf>) {
    let state = app.state::<AppState>();
    let data_dir = state.data_dir().to_path_buf();
    let local_root = data_dir.join(domain::BACKUP_DIR);

    let second_folder_error = match &second {
        Some(folder) => domain::copy_backup_to(folder, &data_dir, &backup.name)
            .err()
            .map(|error| error.to_string()),
        None => None,
    };
    // Retention runs on both locations. A failed copy never touches the local
    // backup that just succeeded.
    if let Some(folder) = &second {
        let _ = domain::apply_retention(&domain::second_backups_root(folder), domain_now());
    }
    let _ = domain::apply_retention(&local_root, domain_now());

    let manifest = domain::read_manifest(&local_root, &backup.name)
        .ok()
        .flatten();
    publish_report(&state, &backup, manifest.as_ref(), &second_folder_error);

    let app = app.clone();
    let data_dir = data_dir.clone();
    let local_root = local_root.clone();
    let name = backup.name.clone();
    std::thread::spawn(move || {
        loop {
            let state = app.state::<AppState>();
            if !state.is_unlocked() {
                break;
            }
            match state.with_workspace(|workspace| {
                workspace.verify_backup_step(&data_dir, &name, VERIFY_STEP_BUDGET)
            }) {
                Ok(manifest) => {
                    let report_backup = BackupInfo {
                        name: name.clone(),
                        created_at: manifest.created_at,
                        size_bytes: backup.size_bytes,
                    };
                    publish_report(
                        &state,
                        &report_backup,
                        Some(&manifest),
                        &second_folder_error,
                    );
                    if manifest.is_done() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        if let Some(folder) = &second {
            let _ = domain::apply_retention(&domain::second_backups_root(folder), domain_now());
        }
        let _ = domain::apply_retention(&local_root, domain_now());
        use tauri::Emitter;
        let _ = app.emit("horus-backup-changed", ());
    });
}

fn publish_report(
    state: &AppState,
    backup: &BackupInfo,
    manifest: Option<&VerificationManifest>,
    second_folder_error: &Option<String>,
) {
    let report = BackupReport {
        name: backup.name.clone(),
        created_at: backup.created_at,
        size_bytes: backup.size_bytes,
        verified: manifest.and_then(|manifest| manifest.ok),
        failure: manifest.and_then(|manifest| manifest.failure.clone()),
        second_folder_error: second_folder_error.clone(),
    };
    let mut runtime = state
        .hardening
        .backup
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    runtime.second_folder_error = second_folder_error.clone();
    runtime.last = Some(report);
}

fn domain_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
