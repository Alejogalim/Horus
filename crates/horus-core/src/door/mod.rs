//! The door: one core, two transports.
//!
//! Other apps read Life through the door. There is exactly one tool registry
//! ([`registry`]) and one permission pipeline ([`respond`]); MCP and HTTP are
//! two ways in, with no tool-specific code in either.
//!
//! Every request goes: token → app (hash lookup, constant-time compare) → the
//! vault must be unlocked → scope check → handler → Private and scope filter on
//! the result → access log entry. The checks live in this crate, so a tool
//! written later cannot skip them.
//!
//! # Parts of the door
//!
//! | Module | What it owns |
//! |---|---|
//! | [`apps`] | Paired apps, token hashing, revoke |
//! | [`scopes`] | Scope strings and tag/subtree filters |
//! | [`visibility`] | The Private + scope rule applied to results |
//! | [`registry`] | The tool list both transports are generated from |
//! | [`context`] | What a tool handler receives |
//! | [`log`] | The access log |
//! | [`life`] | The Life tools |
//! | [`inbox`] | The Inbox write tools |
//! | [`collections`] | The collection and entry tools |
//!
//! # Adding a tool from another part of Horus
//!
//! 1. Add `door/<part>.rs` with `pub fn tools() -> Vec<Tool>`.
//! 2. Add one line in [`registry::tools`] beside `super::life::tools()`.
//!
//! That is all: both transports and the whole permission pipeline apply to it.

pub mod apps;
pub mod calendar;
pub mod collections;
pub mod context;
pub mod documents;
pub mod error;
pub mod inbox;
pub mod life;
pub mod log;
pub mod mail;
pub mod projects;
pub mod ratelimit;
pub mod registry;
pub mod scopes;
pub mod semantic;
pub mod service;
pub mod visibility;
pub mod wire;

pub use apps::App;
pub use context::DoorContext;
pub use error::{DoorError, DoorErrorCode, DoorResult};
pub use log::LogEntry;
pub use registry::{find, Tool, ToolOutput};
pub use scopes::AppScopes;
pub use service::Backend;

use crate::domain::Workspace;

/// Milliseconds since the Unix epoch, the unit the vault uses everywhere.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Run one request from a transport.
///
/// The caller must already hold the unlocked workspace. A locked vault never
/// reaches this function: transports answer [`DoorError::locked`] first (see
/// [`service`]).
///
/// Every request that authenticates is logged, including the ones that fail
/// after that point: a refused call is exactly what the owner wants to see.
pub fn respond(
    workspace: &mut Workspace,
    token: &str,
    tool_name: &str,
    input: serde_json::Value,
) -> DoorResult<ToolOutput> {
    respond_logged(workspace, token, tool_name, input, log::KIND_TOOL)
}

/// [`respond`] with the log kind the caller wants recorded.
pub fn respond_logged(
    workspace: &mut Workspace,
    token: &str,
    tool_name: &str,
    input: serde_json::Value,
    kind: &'static str,
) -> DoorResult<ToolOutput> {
    let now = now_ms();
    let app = apps::authenticate(workspace.store().conn(), token)?;

    let result = run(workspace, &app, tool_name, input);

    let (code, count) = match &result {
        Ok(output) => ("ok", output.item_count),
        Err(error) => (error.code.as_str(), 0),
    };
    let conn = workspace.store().conn();
    // A logging failure must not turn a good answer into an error.
    let _ = log::record(conn, app.id, now, kind, tool_name, count, code);
    let _ = apps::touch(conn, app.id, now);
    result
}

/// The part of [`respond`] after authentication, so the error is logged in one
/// place rather than at each step.
fn run(
    workspace: &mut Workspace,
    app: &App,
    tool_name: &str,
    input: serde_json::Value,
) -> DoorResult<ToolOutput> {
    let tool = registry::find(tool_name)
        .ok_or_else(|| DoorError::not_found(format!("there is no tool called {tool_name}")))?;
    scopes::require(&app.scopes, tool.scope)?;
    // Private and scope checks read the page tree; load it once per request.
    let visibility = visibility::Visibility::load(workspace.store().conn(), app.scopes.clone())
        .map_err(DoorError::from)?;
    let context = DoorContext::new(app, workspace, visibility);
    match tool.handler {
        registry::Handler::Vault(handler) => handler(&context, input),
        // Reached only when a Projects tool is called on a path that holds the
        // vault; the normal Projects pipeline runs from the plain store.
        registry::Handler::Projects(_) => Err(DoorError::internal()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::apps;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use serde_json::json;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn paired(ws: &mut Workspace, scopes: AppScopes) -> String {
        let (_app, token) = apps::create(ws.store().conn(), "Claude", scopes, false, 1).unwrap();
        token
    }

    #[test]
    fn search_runs_through_the_registry_and_is_logged() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Chemistry IA", None, None).unwrap();
        let update = {
            use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};
            let doc = Doc::new();
            let fragment = doc.get_or_insert_xml_fragment("default");
            {
                let mut txn = doc.transact_mut();
                let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                paragraph.push_back(&mut txn, XmlTextPrelim::new("colorimeter"));
            }
            let txn = doc.transact();
            txn.encode_state_as_update_v1(&yrs::StateVector::default())
        };
        ws.append_update(page.id, &update).unwrap();
        let token = paired(&mut ws, AppScopes::life_read());

        let output = respond(&mut ws, &token, "search", json!({ "query": "colorimeter" })).unwrap();
        let items = output.value.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], page.id.to_string());

        let app_id: String = ws
            .store()
            .conn()
            .query_row("SELECT id FROM apps", [], |r| r.get(0))
            .unwrap();
        let entries = log::for_app(ws.store().conn(), app_id.parse().unwrap(), 10).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "search");
        assert_eq!(entries[0].result_code, "ok");
        assert_eq!(entries[0].item_count, 1, "the log counts what was returned");

        // A successful get_page is one item, not zero: the log must show that
        // the app read something.
        respond(&mut ws, &token, "get_page", json!({ "id": page.id })).unwrap();
        let entries = log::for_app(ws.store().conn(), app_id.parse().unwrap(), 10).unwrap();
        assert_eq!(entries[0].name, "get_page");
        assert_eq!(entries[0].item_count, 1);
    }

    #[test]
    fn an_unknown_tool_and_a_missing_scope_are_refused_and_logged() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let token = paired(
            &mut ws,
            AppScopes {
                sections: std::collections::BTreeSet::from([
                    crate::door::scopes::COLLECTIONS_READ.to_owned()
                ]),
                ..Default::default()
            },
        );

        let error = respond(&mut ws, &token, "drop_database", json!({})).unwrap_err();
        assert_eq!(error.code, DoorErrorCode::NotFound);

        // A tool whose scope this app lacks is refused before the handler runs.
        let error = respond(&mut ws, &token, "search", json!({ "query": "x" })).unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Forbidden);

        let app_id: String = ws
            .store()
            .conn()
            .query_row("SELECT id FROM apps", [], |r| r.get(0))
            .unwrap();
        let entries = log::for_app(ws.store().conn(), app_id.parse().unwrap(), 10).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.result_code != "ok"));
    }

    #[test]
    fn a_bad_token_is_refused_without_touching_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        paired(&mut ws, AppScopes::life_read());
        let error = respond(&mut ws, "horus_bad", "search", json!({ "query": "x" })).unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Unauthorized);
        let logged: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM door_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(logged, 0, "there is no app to attribute the refusal to");
    }
}
