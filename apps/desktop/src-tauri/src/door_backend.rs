//! The [`Backend`] the transports use: the app's unlocked vault session plus
//! the plain Projects store.
//!
//! The transports run on their own threads and outlive any one command, so they
//! hold `Arc`s rather than a borrow of [`AppState`]. Every request re-reads the
//! session, which is what makes a lock refuse the very next Life request.
//!
//! Projects are different: they live in `projects.db`, so a Projects tool runs
//! from that store whether the vault is locked or not, authenticated against
//! the mirror of the app registry.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use horus_core::domain::Workspace;
use horus_core::door::apps;
use horus_core::door::projects::{self as project_tools, LifeSnapshot};
use horus_core::door::service::Backend;
use horus_core::door::{respond_logged, DoorResult, ToolOutput};
use horus_core::projects::{mirror, ProjectStore};
use serde_json::Value;

use crate::session::Session;

/// The session, the plain store and the data dir the door reads from.
pub struct SessionBackend {
    session: Arc<Session<Workspace>>,
    projects: Arc<Mutex<ProjectStore>>,
    /// Tells the window that a Projects write landed.
    changed: Arc<dyn Fn() + Send + Sync>,
    #[allow(dead_code)]
    data_dir: PathBuf,
}

impl SessionBackend {
    pub fn new(
        session: Arc<Session<Workspace>>,
        projects: Arc<Mutex<ProjectStore>>,
        changed: Arc<dyn Fn() + Send + Sync>,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            session,
            projects,
            changed,
            data_dir,
        }
    }

    fn projects(&self) -> std::sync::MutexGuard<'_, ProjectStore> {
        self.projects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
        if let Some(result) = self.session.with(|workspace| {
            apps::authenticate(workspace.store().conn(), token)
                .map(|_| Value::Array(horus_core::door::registry::describe()))
        }) {
            return Some(result);
        }
        // Locked: only a mirrored app may see the list, and only the Projects
        // tools can answer.
        let store = self.projects();
        if mirror::mirror_row_count(store.conn()).ok()? == 0 {
            return None;
        }
        Some(
            mirror::authenticate(store.conn(), token)
                .map(|_| horus_core::door::service::projects_tools_json()),
        )
    }

    fn call_projects(
        &self,
        token: &str,
        tool: &str,
        input: Value,
        kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        // Lock order is always session then projects, so a command that holds
        // the session and copies the mirror cannot deadlock with this.
        //
        // Life notes are part of the project graph only while unlocked and only
        // for an app with `life:read`; `life_snapshot` enforces the scope.
        let life: Option<LifeSnapshot> = self
            .session
            .with(|workspace| {
                apps::authenticate(workspace.store().conn(), token)
                    .ok()
                    .and_then(|app| {
                        project_tools::life_snapshot(workspace.store().conn(), app.scopes).ok()
                    })
            })
            .flatten();
        let mut store = self.projects();
        if mirror::mirror_row_count(store.conn()).ok()? == 0 {
            return None;
        }
        // A lock may have arrived while the snapshot was being built; never
        // hand Life data out after it.
        let life = if self.session.is_unlocked() {
            life
        } else {
            None
        };
        let changed = self.changed.clone();
        let callback: &(dyn Fn() + Send + Sync) = changed.as_ref();
        Some(project_tools::respond(
            &mut store,
            token,
            tool,
            input,
            kind,
            callback,
            life.as_ref(),
        ))
    }

    fn active_app_count(&self) -> Option<i64> {
        if let Some(count) = self
            .session
            .with(|workspace| apps::active_count(workspace.store().conn()).ok())
        {
            return count;
        }
        mirror::mirror_active_count(self.projects().conn()).ok()
    }

    fn token_is_valid(&self, token: &str) -> bool {
        if let Some(valid) = self
            .session
            .with(|workspace| apps::authenticate(workspace.store().conn(), token).is_ok())
        {
            return valid;
        }
        mirror::authenticate(self.projects().conn(), token).is_ok()
    }

    fn mirror_token_is_valid(&self, token: &str) -> bool {
        mirror::authenticate(self.projects().conn(), token).is_ok()
    }
}
