//! The Inbox tools: an app may write notes into the Inbox, and propose edits
//! to existing pages, but never change a page on its own.
//!
//! Both tools need the `life:inbox` scope and are logged like every other
//! request. `suggest_edit` passes its target through [`DoorContext::require_page`],
//! so a Private page, an out-of-scope subtree and a trashed page all answer
//! `not_found`, exactly as they do for a read.

use serde_json::{json, Value};

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::registry::{
    page_argument, string_argument, HttpMethod, HttpRoute, Section, Tool, ToolOutput,
};
use super::scopes::LIFE_INBOX;
use crate::domain::PageSummary;

fn note_json(page: &PageSummary, app: &str) -> Value {
    json!({
        "id": page.id.to_string(),
        "title": page.title,
        "parent_id": page.parent_id.map(|id| id.to_string()),
        "origin_app": app,
        "created_at": page.created_at,
        "updated_at": page.updated_at,
    })
}

fn add_to_inbox_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {
                "type": "string",
                "description": "The note's title, at most 200 characters."
            },
            "markdown": {
                "type": "string",
                "description": "The note as Markdown (at most 256 KB). It opens in the editor as written."
            }
        },
        "required": ["title", "markdown"],
        "additionalProperties": false
    })
}

/// Drop a note into the Inbox. It becomes a real page there, marked with the
/// writing app's name, and waits for the owner to keep or discard it.
fn add_to_inbox(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let title = string_argument(&input, "title")?;
    let markdown = string_argument(&input, "markdown")?;
    let app = ctx.app_name().to_owned();
    let page = {
        let mut ws = ctx.workspace();
        ws.add_to_inbox(title, markdown, &app)
            .map_err(DoorError::from)?
    };
    Ok(ToolOutput::new(note_json(&page, &app)))
}

fn suggest_edit_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "page_id": {
                "type": "string",
                "description": "The id of the page to propose a new body for, as `search` or `list_pages` return it."
            },
            "markdown": {
                "type": "string",
                "description": "The proposed body as Markdown (at most 256 KB)."
            }
        },
        "required": ["page_id", "markdown"],
        "additionalProperties": false
    })
}

/// Propose a new body for an existing page. Nothing changes until the owner
/// accepts the suggestion in the Inbox.
fn suggest_edit(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let page_id = page_argument(&input, "page_id")?;
    let markdown = string_argument(&input, "markdown")?;
    // Private, out of scope or trashed: the same answer as a page that does
    // not exist, so a proposal cannot confirm that such a page exists.
    ctx.require_page(page_id)?;
    let app = ctx.app_name().to_owned();
    let id = {
        let mut ws = ctx.workspace();
        ws.suggest_edit(page_id, markdown, &app)
            .map_err(DoorError::from)?
    };
    Ok(ToolOutput::new(json!({
        "id": id.to_string(),
        "page_id": page_id.to_string(),
        "origin_app": app,
        "status": "waiting",
    })))
}

/// The Inbox tools. The registry lists them beside the Life tools.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "add_to_inbox",
            description: "Add a Markdown note to the owner's Inbox. It becomes a page there, marked with your name, and waits for review. Use this to save something for later; you cannot edit existing pages this way.",
            input_schema: add_to_inbox_schema,
            scope: LIFE_INBOX,
            section: Section::Life,
            writes: true,
            handler: crate::door::registry::Handler::Vault(add_to_inbox),
        },
        Tool {
            name: "suggest_edit",
            description: "Propose a new Markdown body for an existing page. The proposal waits in the Inbox as a difference; the page changes only if the owner accepts it.",
            input_schema: suggest_edit_schema,
            scope: LIFE_INBOX,
            section: Section::Life,
            writes: true,
            handler: crate::door::registry::Handler::Vault(suggest_edit),
        },
    ]
}

/// The friendly HTTP route: `POST /v1/inbox` with `{title, markdown}`.
pub fn routes() -> Vec<HttpRoute> {
    vec![HttpRoute {
        method: HttpMethod::Post,
        path: "/inbox",
        tool: "add_to_inbox",
        query_aliases: &[],
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::{apps, service, AppScopes, Backend};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
    use std::path::Path;
    use uuid::Uuid;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn app_with(scopes: AppScopes) -> App {
        App {
            id: Uuid::now_v7(),
            name: "Claude Code".into(),
            token_hint: "horus_x".into(),
            scopes,
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn inbox_scopes() -> AppScopes {
        AppScopes {
            sections: BTreeSet::from([
                crate::door::scopes::LIFE_READ.to_owned(),
                LIFE_INBOX.to_owned(),
            ]),
            ..Default::default()
        }
    }

    /// Run a handler the way the door does: same app, same visibility load.
    fn call(ws: &mut Workspace, app: &App, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let visibility = Visibility::load(ws.store().conn(), app.scopes.clone()).unwrap();
        let ctx = DoorContext::new(app, ws, visibility);
        let tool = tools().into_iter().find(|t| t.name == tool).unwrap();
        match tool.handler {
            crate::door::registry::Handler::Vault(handler) => handler(&ctx, input),
            crate::door::registry::Handler::Projects(_) => {
                unreachable!("inbox has no Projects tool")
            }
        }
    }

    fn paragraph_update(text: &str) -> Vec<u8> {
        use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new(text));
        }
        let txn = doc.transact();
        txn.encode_state_as_update_v1(&yrs::StateVector::default())
    }

    #[test]
    fn add_to_inbox_creates_a_waiting_page_with_the_app_origin() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = app_with(inbox_scopes());

        let out = call(
            &mut ws,
            &app,
            "add_to_inbox",
            json!({ "title": "Chem summary", "markdown": "## Facts\n\n- one" }),
        )
        .unwrap();
        assert_eq!(out.value["title"], "Chem summary");
        assert_eq!(out.value["origin_app"], "Claude Code");
        let id = Uuid::parse_str(out.value["id"].as_str().unwrap()).unwrap();

        assert_eq!(ws.inbox_count().unwrap(), 1);
        let listed = ws.list_inbox().unwrap();
        assert_eq!(listed[0].page.id, id);
        assert_eq!(listed[0].origin_app, "Claude Code");
        assert!(ws.page_plain_text(id).unwrap().contains("Facts"));
    }

    #[test]
    fn add_to_inbox_needs_the_inbox_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        // An app paired for reading only. The scope check runs in the door
        // before the handler, so this goes through `respond`, as a real
        // request does.
        let (_app, token) = apps::create(
            ws.store().conn(),
            "Reader",
            AppScopes::life_read(),
            false,
            1,
        )
        .unwrap();
        let error = crate::door::respond(
            &mut ws,
            &token,
            "add_to_inbox",
            json!({ "title": "t", "markdown": "m" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::Forbidden);
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }

    #[test]
    fn add_to_inbox_rejects_bad_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = app_with(inbox_scopes());
        let error = call(&mut ws, &app, "add_to_inbox", json!({ "title": "t" })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::InvalidInput);

        let big = "x".repeat(crate::domain::MAX_INBOX_BODY_BYTES + 1);
        let error = call(
            &mut ws,
            &app,
            "add_to_inbox",
            json!({ "title": "t", "markdown": big }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::InvalidInput);
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }

    #[test]
    fn suggest_edit_waits_in_the_inbox_and_does_not_touch_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();
        ws.append_update(page.id, &paragraph_update("one")).unwrap();
        let app = app_with(inbox_scopes());

        let out = call(
            &mut ws,
            &app,
            "suggest_edit",
            json!({ "page_id": page.id, "markdown": "two" }),
        )
        .unwrap();
        assert_eq!(out.value["status"], "waiting");
        assert_eq!(out.value["origin_app"], "Claude Code");
        assert_eq!(ws.inbox_count().unwrap(), 1);
        let suggestions = ws.list_suggestions().unwrap();
        assert_eq!(suggestions.len(), 1);
        assert!(suggestions[0].base.contains("one"));
        assert!(suggestions[0].proposal.contains("two"));
        // The page itself is untouched until the owner accepts.
        let body = ws.page_markdown(page.id, &|_| None).unwrap();
        assert!(body.contains("one"));
        assert!(!body.contains("two"));
    }

    #[test]
    fn suggest_edit_refuses_private_and_trashed_pages_as_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let private = ws.create_page("Journal", None, None).unwrap();
        ws.set_page_private(private.id, true).unwrap();
        let trashed = ws.create_page("Gone", None, None).unwrap();
        ws.trash_page(trashed.id).unwrap();
        let app = app_with(inbox_scopes());

        for target in [private.id, trashed.id, Uuid::now_v7()] {
            let error = call(
                &mut ws,
                &app,
                "suggest_edit",
                json!({ "page_id": target, "markdown": "x" }),
            )
            .unwrap_err();
            assert_eq!(
                error.code,
                crate::door::DoorErrorCode::NotFound,
                "{target} must answer not_found"
            );
        }
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }

    #[test]
    fn suggest_edit_respects_a_subtree_filter() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let allowed = ws.create_page("School", None, None).unwrap();
        let outside = ws.create_page("Elsewhere", None, None).unwrap();
        let app = app_with(AppScopes {
            sections: BTreeSet::from([
                crate::door::scopes::LIFE_READ.to_owned(),
                LIFE_INBOX.to_owned(),
            ]),
            subtrees: BTreeSet::from([allowed.id]),
            ..Default::default()
        });

        call(
            &mut ws,
            &app,
            "suggest_edit",
            json!({ "page_id": allowed.id, "markdown": "x" }),
        )
        .unwrap();
        let error = call(
            &mut ws,
            &app,
            "suggest_edit",
            json!({ "page_id": outside.id, "markdown": "x" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
    }

    /// Fill the Inbox to one app's share, the cheap way: rows, not Markdown.
    fn fill_waiting(ws: &mut Workspace, app: &str, count: i64) {
        let root = ws.ensure_inbox().unwrap();
        for i in 0..count {
            let page = ws
                .create_page(&format!("Note {i}"), None, Some(root))
                .unwrap();
            ws.store()
                .conn()
                .execute(
                    "UPDATE pages SET origin_app = ?2, inbox_pending = 1 WHERE id = ?1",
                    rusqlite::params![page.id.to_string(), app],
                )
                .unwrap();
        }
    }

    #[test]
    fn a_full_inbox_answers_rate_limited_and_asks_for_review() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = app_with(inbox_scopes());
        fill_waiting(
            &mut ws,
            "Claude Code",
            crate::domain::MAX_INBOX_WAITING_PER_APP,
        );

        let error = call(
            &mut ws,
            &app,
            "add_to_inbox",
            json!({ "title": "t", "markdown": "m" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::RateLimited);
        assert!(
            error.message.contains("review the Inbox"),
            "{}",
            error.message
        );
        // Retrying will not help until the owner acts, so no wait is given.
        assert_eq!(error.retry_after, None);

        let page = ws.create_page("Notes", None, None).unwrap();
        let error = call(
            &mut ws,
            &app,
            "suggest_edit",
            json!({ "page_id": page.id, "markdown": "x" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::RateLimited);
    }

    #[test]
    fn writes_are_logged_under_their_tool_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let (_app, token) =
            apps::create(ws.store().conn(), "Claude Code", inbox_scopes(), false, 1).unwrap();

        crate::door::respond(
            &mut ws,
            &token,
            "add_to_inbox",
            json!({ "title": "Saved", "markdown": "body" }),
        )
        .unwrap();

        let app_id: String = ws
            .store()
            .conn()
            .query_row("SELECT id FROM apps", [], |r| r.get(0))
            .unwrap();
        let entries =
            crate::door::log::for_app(ws.store().conn(), app_id.parse().unwrap(), 10).unwrap();
        assert_eq!(entries[0].name, "add_to_inbox");
        assert_eq!(entries[0].result_code, "ok");
        assert_eq!(entries[0].item_count, 1);
    }

    /// A backend with no unlocked vault, which is all a transport needs to
    /// prove the lock rule for these writes.
    struct LockedBackend;

    impl Backend for LockedBackend {
        fn is_unlocked(&self) -> bool {
            false
        }
        fn call(
            &self,
            _token: &str,
            _tool: &str,
            _input: Value,
            _kind: &'static str,
        ) -> Option<DoorResult<ToolOutput>> {
            None
        }
        fn described_tools(&self, _token: &str) -> Option<DoorResult<Value>> {
            None
        }
        fn active_app_count(&self) -> Option<i64> {
            None
        }
        fn token_is_valid(&self, _token: &str) -> bool {
            false
        }
    }

    #[test]
    fn a_locked_vault_refuses_the_inbox_writes() {
        let error = service::handle(
            &LockedBackend,
            "horus_anything",
            "add_to_inbox",
            json!({ "title": "t", "markdown": "m" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::Locked);

        let error = service::handle(
            &LockedBackend,
            "horus_anything",
            "suggest_edit",
            json!({ "page_id": Uuid::now_v7(), "markdown": "m" }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::Locked);
    }
}
