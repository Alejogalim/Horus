//! Owns the connector processes and their status.
//!
//! Starting Python and loading Camoufox is expensive, so one process per
//! connector is kept for the unlocked session. Every method blocks; callers
//! run them on a blocking thread.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use horus_core::connectors::{
    AuthCheck, ConnectorDescription, ConnectorPaths, ConnectorStatus, ListEventsOutput,
    ListMessagesOutput, ListNotificationsOutput, McpClient,
};
use horus_core::{Error, Result};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// Tools the Connector screen may call. The list is explicit so a typo or a
/// future connector tool cannot be invoked accidentally.
const TEST_TOOLS: &[&str] = &[
    "describe",
    "configure",
    "check_auth",
    "status",
    "list_events",
    "list_notifications",
    "list_messages",
    "list_courses",
    "sign_in_start",
    "sign_in_status",
    "sign_in_finish",
    "sign_in_cancel",
    "clear_session",
    "clear_credentials",
];

const CONFIGURE_TIMEOUT: Duration = Duration::from_secs(60);
const STATUS_TIMEOUT: Duration = Duration::from_secs(60);
const AUTH_TIMEOUT: Duration = Duration::from_secs(240);
const EVENTS_TIMEOUT: Duration = Duration::from_secs(360);
const INBOX_TIMEOUT: Duration = Duration::from_secs(360);

pub struct ConnectorHost {
    paths: ConnectorPaths,
    display_name: String,
    /// Where the connector keeps its browser session, outside every backup.
    /// `None` for a connector whose session is not managed here.
    session_dir: Option<PathBuf>,
    /// The env var that tells the connector where its session lives.
    session_env: &'static str,
    /// The sign-in Horus holds for the unlocked session. Never written anywhere
    /// by this process: it lives in memory until a lock or a sign-out.
    secrets: Mutex<Option<(String, String)>>,
    client: Mutex<Option<McpClient>>,
    stop: AtomicBool,
    /// The "Experimental connectors" switch. Off until the owner turns it on;
    /// shared by both hosts, so one call flips the whole build.
    enabled: Arc<AtomicBool>,
}

impl ConnectorHost {
    fn with_gate(
        paths: ConnectorPaths,
        display_name: &str,
        session_dir: Option<PathBuf>,
        session_env: &'static str,
        enabled: Arc<AtomicBool>,
    ) -> Self {
        Self {
            paths,
            display_name: display_name.to_owned(),
            session_dir,
            session_env,
            secrets: Mutex::new(None),
            client: Mutex::new(None),
            stop: AtomicBool::new(false),
            enabled,
        }
    }

    /// A host the tests can call: no paths, and its own gate already on.
    #[cfg(test)]
    pub fn unavailable() -> Self {
        Self::with_gate(
            ConnectorPaths {
                python: PathBuf::new(),
                entry: PathBuf::new(),
            },
            "Vklass",
            None,
            "HORUS_VKLASS_SESSION_DIR",
            Arc::new(AtomicBool::new(true)),
        )
    }

    /// A real host whose gate is on, for the ignored tests that need a venv.
    #[cfg(test)]
    fn enabled(paths: ConnectorPaths, display_name: &str) -> Self {
        Self::with_gate(
            paths,
            display_name,
            None,
            if display_name == "Google" {
                "HORUS_GOOGLE_SESSION_DIR"
            } else {
                "HORUS_VKLASS_SESSION_DIR"
            },
            Arc::new(AtomicBool::new(true)),
        )
    }

    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    pub fn available(&self) -> bool {
        self.paths.available()
    }

    /// Where the interpreter and entry point were resolved, for the setup
    /// checklist. Reading it starts nothing.
    pub fn paths(&self) -> &ConnectorPaths {
        &self.paths
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Called after an unlock, before the background loop starts.
    pub fn resume(&self) {
        self.stop.store(false, Ordering::SeqCst);
    }

    /// Stop without waiting for a sync that is already talking to Vklass.
    /// Locking forgets the password too.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.client.try_lock() {
            guard.take();
        }
        *lock(&self.secrets) = None;
    }

    /// Replace the sign-in held for the next process, or forget it.
    pub fn set_secrets(&self, secrets: Option<(String, String)>) {
        *lock(&self.secrets) = secrets;
    }

    /// The `configure` secrets for a fresh process: the sign-in in memory, or
    /// an empty object when there is none.
    fn secrets_json(&self) -> Value {
        match lock(&self.secrets).as_ref() {
            Some((username, password)) => {
                json!({ "username": username, "password": password })
            }
            None => json!({}),
        }
    }

    pub fn status(&self) -> Result<ConnectorStatus> {
        let value =
            self.with_client(|client| client.call_tool("status", json!({}), STATUS_TIMEOUT))?;
        parse("status", value)
    }

    pub fn list_events(&self, from: &str, to: &str) -> Result<ListEventsOutput> {
        let value = self.with_client(|client| {
            client.call_tool(
                "list_events",
                json!({ "from": from, "to": to }),
                EVENTS_TIMEOUT,
            )
        })?;
        parse("list_events", value)
    }

    /// Call one connector tool for the Connector screen.
    pub fn call_test(&self, tool: &str, args: Value) -> Result<Value> {
        if !TEST_TOOLS.contains(&tool) {
            return Err(Error::InvalidInput(format!(
                "{tool} is not a connector tool"
            )));
        }
        self.with_client(|client| client.call_tool(tool, args, INBOX_TIMEOUT))
    }

    /// Call one of the optional sign-in tools; these may take as long as a
    /// browser launch plus the manual wait.
    pub fn call_sign_in(&self, tool: &str, args: Value) -> Result<Value> {
        if !matches!(
            tool,
            "sign_in_start" | "sign_in_status" | "sign_in_finish" | "sign_in_cancel"
        ) {
            return Err(Error::InvalidInput(format!("{tool} is not a sign-in tool")));
        }
        self.with_client(|client| client.call_tool(tool, args, AUTH_TIMEOUT))
    }

    pub fn list_notifications(&self, since: &str) -> Result<ListNotificationsOutput> {
        let value = self.with_client(|client| {
            client.call_tool(
                "list_notifications",
                json!({ "since": since }),
                INBOX_TIMEOUT,
            )
        })?;
        parse("list_notifications", value)
    }

    pub fn list_messages(&self, since: &str, cursor: Option<&str>) -> Result<ListMessagesOutput> {
        self.list_messages_refresh(since, cursor, None)
    }

    /// `refresh` asks connectors that keep a warm tab to navigate before
    /// answering. `None` leaves the choice to the connector.
    pub fn list_messages_refresh(
        &self,
        since: &str,
        cursor: Option<&str>,
        refresh: Option<bool>,
    ) -> Result<ListMessagesOutput> {
        let mut arguments = json!({ "since": since, "cursor": cursor });
        if let Some(refresh) = refresh {
            arguments["refresh"] = json!(refresh);
        }
        let value =
            self.with_client(|client| client.call_tool("list_messages", arguments, INBOX_TIMEOUT))?;
        parse("list_messages", value)
    }

    /// Prove the credentials in the connector once, then keep them in memory
    /// for the unlocked session. Nothing is written to disk on the way.
    pub fn set_credentials(&self, username: &str, password: &str) -> Result<ConnectorStatus> {
        let previous = lock(&self.secrets).clone();
        let value = self.with_client(|client| {
            client.call_tool(
                "configure",
                json!({
                    "settings": {},
                    "secrets": { "username": username, "password": password },
                }),
                CONFIGURE_TIMEOUT,
            )?;
            client.call_tool("clear_session", json!({}), CONFIGURE_TIMEOUT)?;
            client.call_tool("check_auth", json!({}), AUTH_TIMEOUT)
        });
        let check: AuthCheck = match value.and_then(|value| parse("check_auth", value)) {
            Ok(check) => check,
            Err(error) => {
                *lock(&self.secrets) = previous;
                return Err(error);
            }
        };
        if !check.ok {
            *lock(&self.secrets) = previous;
            return Err(Error::Connector(
                check
                    .message
                    .unwrap_or_else(|| "Vklass rejected the sign-in".into()),
            ));
        }
        *lock(&self.secrets) = Some((username.to_owned(), password.to_owned()));
        self.status()
    }

    pub fn sign_out(&self, remove_credentials: bool) -> Result<ConnectorStatus> {
        self.with_client(|client| {
            if remove_credentials {
                client.call_tool("clear_credentials", json!({}), CONFIGURE_TIMEOUT)?;
            }
            client.call_tool("clear_session", json!({}), CONFIGURE_TIMEOUT)?;
            Ok(())
        })?;
        // The connector already clears the session; this is the belt-and-braces
        // removal for a file some other build may have left behind.
        if let Some(dir) = self.session_dir.as_deref() {
            let _ = std::fs::remove_file(dir.join("storage_state.json"));
        }
        if remove_credentials {
            *lock(&self.secrets) = None;
        }
        self.status()
    }

    fn with_client<T>(&self, f: impl FnOnce(&mut McpClient) -> Result<T>) -> Result<T> {
        if !self.is_enabled() {
            return Err(Error::Connector(
                "experimental connectors are turned off".into(),
            ));
        }
        if self.stop.load(Ordering::SeqCst) {
            return Err(Error::Connector(format!(
                "the {} connector is stopping",
                self.display_name
            )));
        }
        let mut guard = lock(&self.client);
        if guard
            .as_mut()
            .map(|client| !client.is_running())
            .unwrap_or(false)
        {
            *guard = None;
        }
        if guard.is_none() {
            if !self.paths.available() {
                return Err(Error::Connector(format!(
                    "the {} connector is not installed (looked for {})",
                    self.display_name,
                    self.paths.entry.display()
                )));
            }
            let mut envs: Vec<(&str, &Path)> = Vec::new();
            if let Some(dir) = self.session_dir.as_deref() {
                create_private_dir(dir)?;
                envs.push((self.session_env, dir));
            }
            let mut client = McpClient::spawn(&self.paths.python, &self.paths.entry, &envs)?;
            client.initialize()?;
            let description: ConnectorDescription = parse(
                "describe",
                client.call_tool("describe", json!({}), CONFIGURE_TIMEOUT)?,
            )?;
            if description.contract_version != 1 {
                return Err(Error::Connector(format!(
                    "the connector speaks contract version {}, not 1",
                    description.contract_version
                )));
            }
            client.call_tool(
                "configure",
                json!({ "settings": {}, "secrets": self.secrets_json() }),
                CONFIGURE_TIMEOUT,
            )?;
            *guard = Some(client);
        }
        let result = f(guard.as_mut().expect("client was just ensured"));
        if result.is_err() {
            // A timed-out request already killed the process; making the next
            // call start a fresh one is cheaper than guessing.
            if guard
                .as_mut()
                .map(|client| !client.is_running())
                .unwrap_or(false)
            {
                *guard = None;
            }
        }
        result
    }
}

/// One Horus source and the connector process that answers for it.
///
/// Sources are what the vault stores. `gmail` and `classroom` are two sources
/// of the same Google connector process, so they share one browser profile.
#[derive(Debug, Clone, Copy)]
pub struct SourceSpec {
    pub id: &'static str,
    pub connector_id: &'static str,
    pub display_name: &'static str,
}

pub const SOURCES: &[SourceSpec] = &[
    SourceSpec {
        id: "vklass",
        connector_id: "vklass",
        display_name: "Vklass",
    },
    SourceSpec {
        id: "gmail",
        connector_id: "google",
        display_name: "Gmail",
    },
    SourceSpec {
        id: "classroom",
        connector_id: "google",
        display_name: "Google Classroom",
    },
];

impl SourceSpec {
    pub fn get(source_id: &str) -> Option<&'static SourceSpec> {
        SOURCES.iter().find(|source| source.id == source_id)
    }
}

/// The connectors this build can start. One MCP process per connector; the
/// app may keep several warm at once.
pub struct Connectors {
    pub vklass: ConnectorHost,
    pub google: ConnectorHost,
    /// The experimental switch both hosts consult. Off by default.
    enabled: Arc<AtomicBool>,
}

impl Connectors {
    /// `root` holds the connector packages; `data_dir` is the vault's folder,
    /// where the browser session lives in a private subfolder outside backups.
    pub fn new(root: &Path, data_dir: &Path) -> Self {
        let enabled = Arc::new(AtomicBool::new(false));
        let vklass_venv = data_dir.join("connectors").join("vklass").join(".venv");
        let google_venv = data_dir.join("connectors").join("google").join(".venv");
        Self {
            vklass: ConnectorHost::with_gate(
                ConnectorPaths::resolve_with_venv(
                    "VKLASS",
                    &root.join("vklass"),
                    Some(&vklass_venv),
                ),
                "Vklass",
                Some(data_dir.join("connectors").join("vklass").join("session")),
                "HORUS_VKLASS_SESSION_DIR",
                Arc::clone(&enabled),
            ),
            google: ConnectorHost::with_gate(
                ConnectorPaths::resolve_with_venv(
                    "GOOGLE",
                    &root.join("google"),
                    Some(&google_venv),
                ),
                "Google",
                Some(data_dir.join("connectors").join("google").join("session")),
                "HORUS_GOOGLE_SESSION_DIR",
                Arc::clone(&enabled),
            ),
            enabled,
        }
    }

    #[cfg(test)]
    pub fn unavailable() -> Self {
        let enabled = Arc::new(AtomicBool::new(false));
        Self {
            vklass: ConnectorHost::with_gate(
                ConnectorPaths {
                    python: PathBuf::new(),
                    entry: PathBuf::new(),
                },
                "Vklass",
                None,
                "HORUS_VKLASS_SESSION_DIR",
                Arc::clone(&enabled),
            ),
            google: ConnectorHost::with_gate(
                ConnectorPaths {
                    python: PathBuf::new(),
                    entry: PathBuf::new(),
                },
                "Google",
                None,
                "HORUS_GOOGLE_SESSION_DIR",
                Arc::clone(&enabled),
            ),
            enabled,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Apply the "Experimental connectors" switch. Turning it off stops both
    /// hosts without touching the lock's `stop` flag, so a later unlock still
    /// resumes the hosts as it always did; the switch is what refuses calls.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.stop_all();
            // Undo the stop a lock would otherwise leave behind: being off is
            // the switch's job, and re-enabling must not need an unlock.
            self.resume_all();
        }
    }

    pub fn get(&self, id: &str) -> Option<&ConnectorHost> {
        match id {
            "vklass" => Some(&self.vklass),
            "google" => Some(&self.google),
            _ => None,
        }
    }

    /// Resolve a stored source to its connector process.
    pub fn for_source(&self, source_id: &str) -> Option<&ConnectorHost> {
        let spec = SourceSpec::get(source_id)?;
        self.get(spec.connector_id)
    }

    pub fn stop_all(&self) {
        self.vklass.stop();
        self.google.stop();
    }

    pub fn resume_all(&self) {
        self.vklass.resume();
        self.google.resume();
    }
}

fn parse<T: DeserializeOwned>(tool: &str, value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| {
        Error::Connector(format!(
            "{tool}: the connector sent an unexpected answer ({e})"
        ))
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Create the session folder and make it private to the owner where the
/// platform supports modes. Windows relies on the profile's ACL.
fn create_private_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| {
        Error::Connector(format!(
            "the connector session folder could not be created: {e}"
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| {
            Error::Connector(format!(
                "the connector session folder could not be made private: {e}"
            ))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    #[ignore = "needs the local Python connector and its venv"]
    fn lists_fixture_events() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let session =
            std::env::temp_dir().join(format!("horus-vklass-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&session).unwrap();
        std::env::set_var("HORUS_VKLASS_SESSION_DIR", &session);
        std::env::set_var("VKLASS_FIXTURES", "1");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../connectors/vklass");
        let host = ConnectorHost::enabled(ConnectorPaths::resolve(&dir), "Vklass");
        let output = host.list_events("2026-11-06", "2026-12-13").unwrap();
        assert_eq!(output.events.len(), 4);
        assert_eq!(output.covered.from, "2026-11-06");
        let notifications = host
            .list_notifications("2026-11-01T00:00:00+00:00")
            .unwrap();
        assert_eq!(notifications.notifications.len(), 2);
        let messages = host
            .list_messages("2026-11-01T00:00:00+00:00", None)
            .unwrap();
        assert_eq!(messages.messages.len(), 2);
        let courses = host
            .call_test("list_courses", serde_json::json!({}))
            .unwrap();
        assert_eq!(courses["courses"].as_array().map(Vec::len), Some(2));
        std::env::remove_var("VKLASS_FIXTURES");
        std::env::remove_var("HORUS_VKLASS_SESSION_DIR");
    }
    #[test]
    fn the_switch_is_off_by_default_and_refuses_calls_before_spawning() {
        let connectors = Connectors::unavailable();
        assert!(!connectors.is_enabled());
        // The refusal comes before the install check and before any spawn, so
        // even a build with the venv installed cannot start Python.
        let error = connectors.vklass.status().unwrap_err();
        assert!(
            matches!(&error, Error::Connector(message) if message.contains("turned off")),
            "{error}"
        );

        connectors.set_enabled(true);
        let error = connectors.vklass.status().unwrap_err();
        assert!(
            matches!(&error, Error::Connector(message) if message.contains("not installed")),
            "{error}"
        );
    }

    #[test]
    fn turning_the_switch_off_takes_the_hosts_down_and_frees_the_lock_flag() {
        let connectors = Connectors::unavailable();
        connectors.set_enabled(true);
        assert!(connectors.vklass.is_enabled() && connectors.google.is_enabled());
        connectors
            .vklass
            .set_secrets(Some(("alice".into(), "hunter2".into())));

        connectors.set_enabled(false);
        assert!(!connectors.is_enabled());
        assert!(!connectors.vklass.is_enabled() && !connectors.google.is_enabled());
        // What stop_all leaves behind: nothing is held for a next process.
        assert!(lock(&connectors.vklass.secrets).is_none());
        assert!(lock(&connectors.vklass.client).is_none());
        // And the lock's own flag is not set: the switch is what refuses calls,
        // so turning it back on needs no unlock.
        assert!(!connectors.vklass.stop.load(Ordering::SeqCst));
        assert!(!connectors.google.stop.load(Ordering::SeqCst));
    }

    #[test]
    fn locking_forgets_the_sign_in_held_in_memory() {
        let host = ConnectorHost::unavailable();
        host.set_secrets(Some(("alice".into(), "hunter2".into())));
        assert_eq!(
            lock(&host.secrets).clone(),
            Some(("alice".into(), "hunter2".into()))
        );
        host.stop();
        assert_eq!(lock(&host.secrets).clone(), None);
    }

    #[test]
    fn sources_resolve_to_their_connector_process() {
        let connectors = Connectors::new(Path::new("."), Path::new("."));
        assert_eq!(
            connectors.for_source("gmail").unwrap().display_name(),
            "Google"
        );
        assert_eq!(
            connectors.for_source("classroom").unwrap().display_name(),
            "Google"
        );
        assert_eq!(
            connectors.for_source("vklass").unwrap().display_name(),
            "Vklass"
        );
        assert!(connectors.for_source("unknown").is_none());
        assert_eq!(SourceSpec::get("gmail").unwrap().connector_id, "google");
    }

    #[test]
    fn connector_screen_rejects_unknown_tools() {
        let host = ConnectorHost::unavailable();
        let error = host.call_test("shell", serde_json::json!({})).unwrap_err();
        assert!(matches!(error, Error::InvalidInput(_)));
    }

    #[test]
    #[ignore = "needs the local Python connector and its venv"]
    fn starts_and_reports_status() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let session =
            std::env::temp_dir().join(format!("horus-vklass-status-{}", std::process::id()));
        std::fs::create_dir_all(&session).unwrap();
        std::env::set_var("HORUS_VKLASS_SESSION_DIR", &session);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../connectors/vklass");
        let host = ConnectorHost::enabled(ConnectorPaths::resolve(&dir), "Vklass");
        assert!(host.available());
        host.status().unwrap();
        std::env::remove_var("HORUS_VKLASS_SESSION_DIR");
    }

    #[test]
    #[ignore = "needs the local Python connector and its venv"]
    fn google_lists_fixture_data() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let session =
            std::env::temp_dir().join(format!("horus-google-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&session).unwrap();
        std::env::set_var("HORUS_GOOGLE_SESSION_DIR", &session);
        std::env::set_var("GOOGLE_FIXTURES", "1");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../connectors/google");
        let host = ConnectorHost::enabled(ConnectorPaths::resolve_with("GOOGLE", &dir), "Google");
        assert!(host.available());
        let events = host.list_events("2026-11-15", "2026-11-30").unwrap();
        assert_eq!(events.events.len(), 2);
        let messages = host
            .list_messages("2026-10-01T00:00:00+00:00", None)
            .unwrap();
        assert_eq!(messages.messages.len(), 2);
        let courses = host
            .call_test("list_courses", serde_json::json!({}))
            .unwrap();
        assert_eq!(courses["courses"].as_array().map(Vec::len), Some(2));
        let sign_in = host
            .call_sign_in("sign_in_status", serde_json::json!({}))
            .unwrap();
        assert_eq!(sign_in["state"], "idle");
        std::env::remove_var("GOOGLE_FIXTURES");
        std::env::remove_var("HORUS_GOOGLE_SESSION_DIR");
    }
}
