//! The [`Backend`] the transports use: the app's unlocked vault session.
//!
//! The transports run on their own threads and outlive any one command, so they
//! hold `Arc`s rather than a borrow of [`AppState`]. Every request re-reads the
//! session, which is what makes a lock refuse the very next request.

use std::path::PathBuf;
use std::sync::Arc;

use horus_core::domain::Workspace;
use horus_core::door::apps;
use horus_core::door::service::Backend;
use horus_core::door::{respond_logged, DoorResult, ToolOutput};
use serde_json::Value;

use crate::session::Session;

/// The session and data dir the door reads from.
pub struct SessionBackend {
    session: Arc<Session<Workspace>>,
    #[allow(dead_code)]
    data_dir: PathBuf,
}

impl SessionBackend {
    pub fn new(session: Arc<Session<Workspace>>, data_dir: PathBuf) -> Self {
        Self { session, data_dir }
    }
}

impl Backend for SessionBackend {
    fn is_unlocked(&self) -> bool {
        self.session.is_unlocked()
    }

    fn call(
        &self,
        token: &str,
        tool: &str,
        input: Value,
        kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        self.session
            .with(|workspace| respond_logged(workspace, token, tool, input, kind))
    }

    fn described_tools(&self, token: &str) -> Option<DoorResult<Value>> {
        self.session.with(|workspace| {
            apps::authenticate(workspace.store().conn(), token)
                .map(|_| Value::Array(horus_core::door::registry::describe()))
        })
    }

    fn active_app_count(&self) -> Option<i64> {
        self.session
            .with(|workspace| apps::active_count(workspace.store().conn()).ok())
            .flatten()
    }

    fn token_is_valid(&self, token: &str) -> bool {
        self.session
            .with(|workspace| apps::authenticate(workspace.store().conn(), token).is_ok())
            .unwrap_or(false)
    }
}
