//! Connector contract types and a minimal MCP stdio client.
//!
//! Vklass is the first connector. Its Python program lives outside Horus in
//! `connectors/vklass` (development) or the packaged app resources later.

use std::path::{Path, PathBuf};

mod contract;
pub mod mcp;

pub use contract::{
    AuthCheck, ConnectorDescription, ConnectorEvent, ConnectorMessage, ConnectorNotification,
    ConnectorStatus, CoveredWindow, ListEventsOutput, ListMessagesOutput, ListNotificationsOutput,
    SyncReport,
};
pub use mcp::McpClient;

/// The one source id Horus stores Vklass events under.
pub const VKLASS_SOURCE_ID: &str = "vklass";

/// Fixed namespace for deterministic event ids across every device.
/// Changing it would orphan every stored event.
const EVENT_NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x0d3a9d7e_5f3c_4a2b_9c81_1e6b7a4d2f90);
const NOTIFICATION_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_u128(0x8e7c5b1a_2d4f_4b63_9a10_6c5d8e7f2a31);
const MESSAGE_NAMESPACE: uuid::Uuid = uuid::Uuid::from_u128(0x3f9b2c4d_6e8a_4c17_b5d0_9a1e7f3c8b62);

/// Where to find the Python connector. Everything is overridable so a dev
/// checkout, a test fixture and a future packaged app can all use it.
#[derive(Debug, Clone)]
pub struct ConnectorPaths {
    pub python: PathBuf,
    pub entry: PathBuf,
}

impl ConnectorPaths {
    pub fn resolve(default_dir: &Path) -> Self {
        Self::resolve_with("VKLASS", default_dir)
    }

    /// Resolve one connector's process using `HORUS_<PREFIX>_CONNECTOR_*`.
    pub fn resolve_with(prefix: &str, default_dir: &Path) -> Self {
        let dir = std::env::var_os(format!("HORUS_{prefix}_CONNECTOR_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| default_dir.to_path_buf());
        let python = std::env::var_os(format!("HORUS_{prefix}_CONNECTOR_PYTHON"))
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    dir.join(".venv").join("Scripts").join("python.exe")
                } else {
                    dir.join(".venv").join("bin").join("python")
                }
            });
        let entry = std::env::var_os(format!("HORUS_{prefix}_CONNECTOR_ENTRY"))
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("run.py"));
        Self { python, entry }
    }

    pub fn available(&self) -> bool {
        self.python.is_file() && self.entry.is_file()
    }
}

/// Deterministic Horus id for one connector event.
pub fn stable_event_id(source_id: &str, external_id: &str) -> String {
    uuid::Uuid::new_v5(
        &EVENT_NAMESPACE,
        format!("event:{source_id}:{external_id}").as_bytes(),
    )
    .to_string()
}

/// Deterministic Horus id for one connector notification.
pub fn stable_notification_id(source_id: &str, external_id: &str) -> String {
    uuid::Uuid::new_v5(
        &NOTIFICATION_NAMESPACE,
        format!("notification:{source_id}:{external_id}").as_bytes(),
    )
    .to_string()
}

/// Deterministic Horus id for one connector message thread.
pub fn stable_message_id(source_id: &str, external_id: &str) -> String {
    uuid::Uuid::new_v5(
        &MESSAGE_NAMESPACE,
        format!("message:{source_id}:{external_id}").as_bytes(),
    )
    .to_string()
}
