//! The request service both transports call.
//!
//! A transport only has to: read a token and a tool call, ask [`handle`], and
//! write the result out. Everything that decides whether a request may read
//! anything happens here, once:
//!
//! 1. The vault is locked → `locked`. (Authentication needs the vault's own
//!    database, so a locked Horus can say nothing else. That is also the rule:
//!    a locked vault refuses every door request.)
//! 2. The token is hashed and looked up, compared in constant time → `unauthorized`.
//! 3. The tool's scope is required → `forbidden`.
//! 4. The handler runs; Private and scope filters apply to its result.
//! 5. The request is written to the access log.
//!
//! [`Backend`] is the small surface a transport needs, so this whole pipeline is
//! unit tested without Tauri or a socket.

use serde_json::{json, Value};

use super::error::{DoorError, DoorResult};
use super::log::{KIND_RESOURCE, KIND_TOOL};
use super::registry::ToolOutput;

/// The unlocked vault, as a transport can reach it. Implemented by the Tauri
/// app over its session; tests implement it over a plain workspace.
///
/// Deliberately free of generics so a transport can hold it as `&dyn Backend`.
pub trait Backend: Send + Sync {
    fn is_unlocked(&self) -> bool;

    /// Run one authenticated request while unlocked, or return `None` while
    /// locked. The implementation calls [`super::respond_logged`], so the
    /// whole permission pipeline runs inside the vault lock.
    fn call(
        &self,
        token: &str,
        tool: &str,
        input: Value,
        kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>>;

    /// The tool list for an authenticated caller, or `None` while locked.
    fn described_tools(&self, token: &str) -> Option<DoorResult<Value>>;

    /// Run one Projects tool, which needs no unlocked vault. `None` when no
    /// mirrored app can use the door, so the transport answers `locked`.
    fn call_projects(
        &self,
        _token: &str,
        _tool: &str,
        _input: Value,
        _kind: &'static str,
    ) -> Option<DoorResult<ToolOutput>> {
        None
    }

    /// Whether `token` names a live app in the Projects mirror. Only used to
    /// pick the right rate-limit bucket; the request authenticates again.
    fn mirror_token_is_valid(&self, _token: &str) -> bool {
        false
    }

    /// The tool list for an authenticated caller, split by what can answer
    /// right now, or `None` while locked. The transports run only while this
    /// is above zero.
    fn active_app_count(&self) -> Option<i64>;

    /// Whether `token` names a live app, without running a tool. Used only to
    /// pick the right rate-limit bucket; the request itself authenticates again.
    fn token_is_valid(&self, token: &str) -> bool;
}

/// Run one tool call. The named tool must exist.
pub fn handle(
    backend: &dyn Backend,
    token: &str,
    tool: &str,
    input: Value,
) -> DoorResult<ToolOutput> {
    handle_as(backend, token, tool, input, KIND_TOOL)
}

/// Run a friendly HTTP route, logged as a resource fetch rather than a tool
/// call, which is what the owner sees in the access log.
pub fn handle_resource(
    backend: &dyn Backend,
    token: &str,
    tool: &str,
    input: Value,
) -> DoorResult<ToolOutput> {
    handle_as(backend, token, tool, input, KIND_RESOURCE)
}

fn handle_as(
    backend: &dyn Backend,
    token: &str,
    tool: &str,
    input: Value,
    kind: &'static str,
) -> DoorResult<ToolOutput> {
    // A Projects tool runs from the plain store, so it answers while locked.
    // Everything else needs the unlocked vault and says so.
    let project_tool =
        super::registry::find(tool).is_some_and(|tool| tool.section.answers_locked());
    if project_tool {
        return match backend.call_projects(token, tool, input, kind) {
            Some(result) => result,
            None => Err(DoorError::locked()),
        };
    }
    if !backend.is_unlocked() {
        return Err(DoorError::locked());
    }
    match backend.call(token, tool, input, kind) {
        // Locked between the check and the call: same answer as above.
        None => Err(DoorError::locked()),
        Some(result) => result,
    }
}

/// The tool list, for MCP's `tools/list` and `GET /v1/tools`. The token is
/// checked first, so an unpaired caller learns nothing about the tools.
///
/// While locked the backend answers with the Projects tools only, because they
/// are the only ones that can run.
pub fn tools_list(backend: &dyn Backend, token: &str) -> DoorResult<Value> {
    match backend.described_tools(token) {
        Some(result) => result,
        None => Err(DoorError::locked()),
    }
}

/// The tools that answer while the vault is locked. Used by a backend that has
/// a Projects mirror and no open vault.
pub fn projects_tools_json() -> Value {
    Value::Array(
        super::registry::describe()
            .into_iter()
            .filter(|tool| {
                tool["name"]
                    .as_str()
                    .and_then(super::registry::find)
                    .is_some_and(|found| found.section.answers_locked())
            })
            .collect(),
    )
}

/// The tool list with no authentication, for `GET /v1/tools` before a vault is
/// unlocked. It carries no vault data: only names, descriptions and schemas.
pub fn public_tools() -> Value {
    json!({
        "version": super::wire::PROTOCOL_VERSION,
        "tools": super::registry::describe(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::door::{apps, scopes::AppScopes};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;
    use std::sync::Mutex;

    /// A backend over an owned workspace, which can also stand in for a locked
    /// app by holding no workspace.
    struct TestBackend {
        workspace: Mutex<Option<Workspace>>,
    }

    impl TestBackend {
        fn unlocked(dir: &Path) -> Self {
            let ws = Workspace::create_with_params(
                dir,
                &SecretString::from("correct horse battery".to_owned()),
                KdfParams::OWASP_MIN,
            )
            .unwrap();
            Self {
                workspace: Mutex::new(Some(ws)),
            }
        }

        fn locked() -> Self {
            Self {
                workspace: Mutex::new(None),
            }
        }
    }

    impl Backend for TestBackend {
        fn is_unlocked(&self) -> bool {
            self.workspace
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some()
        }

        fn call(
            &self,
            token: &str,
            tool: &str,
            input: Value,
            kind: &'static str,
        ) -> Option<DoorResult<ToolOutput>> {
            self.with_workspace(|ws| super::super::respond_logged(ws, token, tool, input, kind))
        }

        fn described_tools(&self, token: &str) -> Option<DoorResult<Value>> {
            self.with_workspace(|ws| {
                super::super::apps::authenticate(ws.store().conn(), token)
                    .map(|_| Value::Array(super::super::registry::describe()))
            })
        }

        fn active_app_count(&self) -> Option<i64> {
            self.with_workspace(|ws| super::super::apps::active_count(ws.store().conn()).ok())
                .flatten()
        }

        fn token_is_valid(&self, token: &str) -> bool {
            self.with_workspace(|ws| {
                super::super::apps::authenticate(ws.store().conn(), token).is_ok()
            })
            .unwrap_or(false)
        }
    }

    impl TestBackend {
        fn with_workspace<T>(&self, f: impl FnOnce(&mut Workspace) -> T) -> Option<T> {
            let mut guard = self
                .workspace
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.as_mut().map(f)
        }
    }

    fn token(backend: &TestBackend) -> String {
        backend
            .with_workspace(|ws| {
                apps::create(
                    ws.store().conn(),
                    "Claude",
                    AppScopes::life_read(),
                    false,
                    1,
                )
                .unwrap()
                .1
            })
            .unwrap()
    }

    #[test]
    fn a_locked_vault_refuses_every_request_including_the_tool_list() {
        let backend = TestBackend::locked();
        // The lock is checked before the tool is even looked up, so every tool
        // — including the semantic ones — answers the same way.
        for tool in ["search", "semantic_search", "changes_since"] {
            let error = handle(&backend, "horus_anything", tool, json!({})).unwrap_err();
            assert_eq!(error.code, super::super::DoorErrorCode::Locked);
            assert!(
                error.message.contains("Horus is locked"),
                "{}",
                error.message
            );
        }

        let error = tools_list(&backend, "horus_anything").unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::Locked);
    }

    #[test]
    fn an_unlocked_vault_answers_and_logs() {
        let dir = tempfile::tempdir().unwrap();
        let backend = TestBackend::unlocked(dir.path());
        let token = token(&backend);
        let page = backend
            .with_workspace(|ws| ws.create_page("Chem", None, None).unwrap())
            .unwrap();

        let output = handle(&backend, &token, "list_pages", json!({})).unwrap();
        assert_eq!(output.value[0]["id"], page.id.to_string());

        let tools = tools_list(&backend, &token).unwrap();
        assert!(tools
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "search"));
    }

    #[test]
    fn a_resource_fetch_is_logged_as_a_resource() {
        let dir = tempfile::tempdir().unwrap();
        let backend = TestBackend::unlocked(dir.path());
        let token = token(&backend);
        backend.with_workspace(|ws| ws.create_page("Chem", None, None).unwrap());

        handle_resource(&backend, &token, "list_pages", json!({})).unwrap();
        let kinds: Vec<String> = backend
            .with_workspace(|ws| {
                let app_id: String = ws
                    .store()
                    .conn()
                    .query_row("SELECT id FROM apps", [], |r| r.get(0))
                    .unwrap();
                super::super::log::for_app(ws.store().conn(), app_id.parse().unwrap(), 10)
                    .unwrap()
                    .into_iter()
                    .map(|entry| entry.kind)
                    .collect()
            })
            .unwrap();
        assert_eq!(kinds, [KIND_RESOURCE]);
    }

    #[test]
    fn the_public_tool_list_carries_no_vault_data() {
        let listed = public_tools();
        assert!(listed["tools"].as_array().unwrap().len() >= 3);
        assert_eq!(listed["version"], 1);
        let text = serde_json::to_string(&listed).unwrap();
        assert!(!text.contains("horus_"), "no token can appear here");
    }
}
