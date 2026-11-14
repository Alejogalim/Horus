//! Search by meaning and the change feed, through the door.
//!
//! Both tools are filtered by [`super::visibility`] on the way out, and the
//! semantic search applies that filter *before* the ranking cut-off, so a
//! Private page can neither take a result slot nor provide snippet text.
//!
//! The change feed reports ids and times, never content. A page the app may no
//! longer see — trashed, purged, or newly Private — is reported as `removed`,
//! which is what lets a reader forget it without ever learning its title.

use serde_json::{json, Value};

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::life::redact_titles;
use super::registry::{string_argument, HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::{LIFE_READ, SEMANTIC_READ};
use crate::domain::semantic::{
    ChangeKind, DEFAULT_CHANGE_PAGE, DEFAULT_SEMANTIC_RESULTS, MAX_CHANGE_PAGE,
    MAX_SEMANTIC_RESULTS,
};

fn limit_argument(input: &Value, default: usize, max: usize) -> DoorResult<usize> {
    match input.get("limit") {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .map(|n| (n as usize).clamp(1, max))
            .ok_or_else(|| DoorError::invalid_input("`limit` must be a number")),
    }
}

fn semantic_search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "What the page is about, in your own words. Matches meaning, not just words."
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_SEMANTIC_RESULTS,
                "description": "How many pages to return. Default 10."
            }
        },
        "required": ["query"],
        "additionalProperties": false
    })
}

/// Pages closest in meaning, each with its best matching chunk as a snippet.
fn semantic_search(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let query = string_argument(&input, "query")?;
    let limit = limit_argument(&input, DEFAULT_SEMANTIC_RESULTS, MAX_SEMANTIC_RESULTS)?;
    let (hits, hidden_titles) = {
        let mut workspace = ctx.workspace();
        // The visibility filter runs inside the ranking, before it is cut off.
        let hits = workspace
            .semantic_search(query, limit, &|page_id| ctx.can_read_page(page_id))
            .map_err(semantic_error)?;
        // A chunk is Markdown, so a link renders as `[[stored label]]`. That
        // label is the target's title when the link was made, exactly as in
        // `search`; a snippet must not name a page this app cannot see.
        let pages = workspace.list_pages().map_err(DoorError::from)?;
        let mut hidden: Vec<String> = pages
            .iter()
            .filter(|page| !ctx.can_read_page(page.id))
            .map(|page| page.title.trim().to_owned())
            .filter(|title| title.chars().count() >= 3)
            .collect();
        hidden.extend(
            workspace
                .all_documents()
                .map_err(DoorError::from)?
                .into_iter()
                .filter(|document| !ctx.can_read_document(document.id))
                .map(|document| document.name.trim().to_owned())
                .filter(|name| name.chars().count() >= 3),
        );
        (hits, hidden)
    };
    let count = hits.len();
    let value: Vec<Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "id": hit.page.id.to_string(),
                "title": hit.page.title,
                "snippet": redact_titles(&hit.snippet, &hidden_titles),
                "score": (hit.score * 10_000.0).round() / 10_000.0,
            })
        })
        .collect();
    Ok(ToolOutput::counted(Value::Array(value), count))
}

/// A model that is not set up is the owner's choice, not a bug: say so with a
/// code a client can branch on, and a sentence a person can act on.
fn semantic_error(error: crate::Error) -> DoorError {
    match error {
        crate::Error::Embedding(message) => DoorError::unavailable(format!(
            "search by meaning is not available in Horus: {message}"
        )),
        other => DoorError::from(other),
    }
}

fn changes_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "since": {
                "type": ["string", "null"],
                "description": "The `next_cursor` from the previous call. Leave out for everything available."
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_CHANGE_PAGE,
                "description": "How many pages to return. Default 100."
            }
        },
        "additionalProperties": false
    })
}

/// Pages created, updated, trashed or deleted since a cursor. One entry per
/// page, no content: the client calls `get_page` for the ids it wants.
fn changes_since(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let since = match input.get("since") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| DoorError::invalid_input("`since` must be a cursor string"))?,
        ),
    };
    let limit = limit_argument(&input, DEFAULT_CHANGE_PAGE, MAX_CHANGE_PAGE)?;
    let page = {
        let workspace = ctx.workspace();
        workspace
            .changes_since(since, limit)
            .map_err(DoorError::from)?
    };

    let mut changes = Vec::new();
    for change in page.changes {
        let kind = if ctx.can_read_page(change.page_id) {
            match change.kind {
                ChangeKind::Created => "created",
                ChangeKind::Updated => "updated",
                _ => "removed",
            }
        } else {
            match change.kind {
                // The app may have seen this page and now may not: tell it to
                // drop the id, without naming the page.
                ChangeKind::Trashed | ChangeKind::Deleted | ChangeKind::Private => "removed",
                // A page the app never saw, still hidden. Saying anything would
                // only disclose that it exists.
                _ => continue,
            }
        };
        changes.push(json!({
            "id": change.page_id.to_string(),
            "kind": kind,
            "at": change.at,
        }));
    }
    let count = changes.len();
    Ok(ToolOutput::counted(
        json!({
            "changes": changes,
            "next_cursor": page.next_cursor,
            "has_more": page.has_more,
        }),
        count,
    ))
}

/// The search-by-meaning tools. Registered beside the Life tools.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "semantic_search",
            description: "Find pages by meaning, not just words. Returns pages with the closest chunk as a snippet, best first.",
            input_schema: semantic_search_schema,
            scope: SEMANTIC_READ,
            section: Section::Semantic,
            writes: false,
            handler: super::registry::Handler::Vault(semantic_search),
        },
        Tool {
            name: "changes_since",
            description: "Pages created, updated, trashed or deleted since a cursor, one entry per page with no content. Paginated; pass `next_cursor` to continue.",
            input_schema: changes_schema,
            scope: LIFE_READ,
            section: Section::Life,
            writes: false,
            handler: super::registry::Handler::Vault(changes_since),
        },
    ]
}

/// Friendly HTTP routes for the same questions.
pub fn routes() -> Vec<HttpRoute> {
    vec![
        HttpRoute {
            method: HttpMethod::Get,
            path: "/semantic_search",
            tool: "semantic_search",
            query_aliases: &[("q", "query")],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/changes",
            tool: "changes_since",
            query_aliases: &[],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::semantic::FakeEmbedder;
    use crate::domain::{Workspace, HIDDEN_PAGE_TEXT};
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::{AppScopes, DoorErrorCode};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::{BTreeSet, HashMap, HashSet};
    use std::path::Path;
    use uuid::Uuid;
    use yrs::{Doc, ReadTxn, Transact, Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    fn workspace(dir: &Path) -> Workspace {
        let mut ws = Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        ws.set_embedder(Box::new(FakeEmbedder::new()));
        ws
    }

    fn app_with(scopes: AppScopes) -> App {
        App {
            id: Uuid::now_v7(),
            name: "Claude".into(),
            token_hint: "horus_x".into(),
            scopes,
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    fn semantic_app() -> App {
        app_with(AppScopes {
            sections: BTreeSet::from([SEMANTIC_READ.to_owned()]),
            ..Default::default()
        })
    }

    fn page(ws: &mut Workspace, title: &str, text: &str) -> Uuid {
        let page = ws.create_page(title, None, None).unwrap();
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new(text));
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page.id, &update).unwrap();
        page.id
    }

    /// A page whose body links to `target`, with the label the editor stored at
    /// link time (the target's title, in real use).
    fn page_linking_to(ws: &mut Workspace, title: &str, target: Uuid, label: &str) -> Uuid {
        let page = ws.create_page(title, None, None).unwrap();
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new("See "));
            let attrs: HashMap<&str, String> =
                HashMap::from([("pageId", target.to_string()), ("label", label.to_owned())]);
            let element = paragraph.push_back(&mut txn, XmlElementPrelim::empty("pageLink"));
            for (key, value) in attrs {
                element.insert_attribute(&mut txn, key, value);
            }
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page.id, &update).unwrap();
        page.id
    }

    fn call(ws: &mut Workspace, app: &App, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let visibility = Visibility::load(ws.store().conn(), app.scopes.clone()).unwrap();
        let ctx = super::super::context::DoorContext::new(app, ws, visibility);
        let tool = tools().into_iter().find(|t| t.name == tool).unwrap();
        match tool.handler {
            crate::door::registry::Handler::Vault(handler) => handler(&ctx, input),
            crate::door::registry::Handler::Projects(_) => {
                unreachable!("semantic tools are not Projects tools")
            }
        }
    }

    #[test]
    fn semantic_snippets_never_name_a_page_the_app_may_not_see() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = ws.create_page("Secret diary", None, None).unwrap();
        ws.set_page_private(secret.id, true).unwrap();
        // The stored label is the target's title when the link was made, which
        // is exactly what must not reach the app.
        let public = page_linking_to(&mut ws, "Reading list", secret.id, "Secret diary");
        while ws.refresh_embeddings_batch().unwrap() == crate::domain::semantic::EMBED_BATCH {}

        let app = semantic_app();
        let out = call(
            &mut ws,
            &app,
            "semantic_search",
            json!({"query": "Secret diary", "limit": 10}),
        )
        .unwrap();
        let items = out.value.as_array().unwrap();
        let hit = items
            .iter()
            .find(|item| item["id"] == public.to_string())
            .expect("the public linking page is a hit");
        let snippet = hit["snippet"].as_str().unwrap();
        assert!(
            !snippet.contains("Secret diary"),
            "the private title leaked into the snippet: {snippet}"
        );
        assert!(
            snippet.contains(HIDDEN_PAGE_TEXT),
            "the link should keep its neutral placeholder: {snippet}"
        );
        // No other snippet may name it either.
        for item in items {
            let snippet = item["snippet"].as_str().unwrap();
            assert!(!snippet.contains("Secret diary"), "{snippet}");
        }
    }

    #[test]
    fn semantic_search_returns_pages_and_never_a_private_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = page(&mut ws, "Secret diary", "cat cat diary private words");
        let public = page(&mut ws, "Public", "a cat in the garden");
        page(&mut ws, "Bridge", "structural engineering of bridges");
        while ws.refresh_embeddings_batch().unwrap() == crate::domain::semantic::EMBED_BATCH {}
        ws.set_page_private(secret, true).unwrap();

        let app = semantic_app();
        let out = call(
            &mut ws,
            &app,
            "semantic_search",
            json!({"query": "cat diary", "limit": 10}),
        )
        .unwrap();
        let items = out.value.as_array().unwrap();
        assert!(!items.is_empty());
        assert_eq!(out.item_count, items.len());
        assert!(items.iter().all(|item| item["id"] != secret.to_string()));
        for item in items {
            let snippet = item["snippet"].as_str().unwrap();
            assert!(!snippet.contains("diary"), "private text leaked: {snippet}");
        }
        assert_eq!(items[0]["id"], public.to_string());
    }

    #[test]
    fn an_entry_needs_collections_read_for_semantic_search() {
        use crate::door::scopes::COLLECTIONS_READ;
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let book = ws.create_entry(books.id, "Dune").unwrap();
        let doc = Doc::new();
        {
            let fragment = doc.get_or_insert_xml_fragment("default");
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(
                &mut txn,
                XmlTextPrelim::new("a desert planet with giant worms"),
            );
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(book.id, &update).unwrap();
        while ws.refresh_embeddings_batch().unwrap() == crate::domain::semantic::EMBED_BATCH {}

        // Life and semantic scopes alone must not open a collection entry.
        let life_only = app_with(AppScopes {
            sections: BTreeSet::from([SEMANTIC_READ.to_owned(), LIFE_READ.to_owned()]),
            ..Default::default()
        });
        let out = call(
            &mut ws,
            &life_only,
            "semantic_search",
            json!({"query": "desert planet", "limit": 10}),
        )
        .unwrap();
        assert!(out.value.as_array().unwrap().iter().all(|item| {
            item["id"] != book.id.to_string() && item["id"] != books.id.to_string()
        }));

        let with_collections = app_with(AppScopes {
            sections: BTreeSet::from([SEMANTIC_READ.to_owned(), COLLECTIONS_READ.to_owned()]),
            ..Default::default()
        });
        let out = call(
            &mut ws,
            &with_collections,
            "semantic_search",
            json!({"query": "desert planet", "limit": 10}),
        )
        .unwrap();
        assert!(
            out.value
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == book.id.to_string()),
            "collections:read should open the entry"
        );
    }

    #[test]
    fn semantic_search_without_a_model_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        // No embedder and no model folder: the feature is simply not set up.
        let mut ws = Workspace::create_with_params(
            dir.path(),
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        ws.create_page("Cat", None, None).unwrap();
        let (_app, token) = crate::door::apps::create(
            ws.store().conn(),
            "Claude",
            AppScopes {
                sections: BTreeSet::from([SEMANTIC_READ.to_owned()]),
                ..Default::default()
            },
            false,
            1,
        )
        .unwrap();

        let error =
            crate::door::respond(&mut ws, &token, "semantic_search", json!({"query": "cat"}))
                .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Unavailable);
        assert_eq!(error.http_status(), 503);
        assert!(error.message.contains("not available"), "{}", error.message);
    }

    #[test]
    fn semantic_search_without_the_scope_is_refused_by_the_pipeline() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        page(&mut ws, "Cat", "a cat");
        ws.refresh_embeddings_batch().unwrap();
        let (_app, token) = crate::door::apps::create(
            ws.store().conn(),
            "Claude",
            AppScopes::life_read(),
            false,
            1,
        )
        .unwrap();
        // A real request, through the registry pipeline: life:read is not
        // semantic:read, so the handler never runs.
        let error =
            crate::door::respond(&mut ws, &token, "semantic_search", json!({"query": "cat"}))
                .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::Forbidden);
    }

    #[test]
    fn a_private_page_appears_as_removed_for_an_app_that_could_not_see_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let public = ws.create_page("Public", None, None).unwrap();
        let secret = ws.create_page("Secret", None, None).unwrap();
        let app = app_with(AppScopes::life_read());

        let first = call(&mut ws, &app, "changes_since", json!({"limit": 50})).unwrap();
        let kinds: Vec<(String, String)> = first.value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["id"].as_str().unwrap().to_owned(),
                    c["kind"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        assert!(kinds
            .iter()
            .any(|(id, kind)| id == &public.id.to_string() && kind == "created"));
        assert!(kinds
            .iter()
            .any(|(id, kind)| id == &secret.id.to_string() && kind == "created"));

        // The owner marks it Private: the app is told to forget the id.
        ws.set_page_private(secret.id, true).unwrap();
        let cursor = first.value["next_cursor"].as_str().unwrap().to_owned();
        let after = call(
            &mut ws,
            &app,
            "changes_since",
            json!({"since": cursor, "limit": 50}),
        )
        .unwrap();
        let changes = after.value["changes"].as_array().unwrap();
        let own: Vec<&Value> = changes
            .iter()
            .filter(|c| c["id"] == secret.id.to_string())
            .collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0]["kind"], "removed");

        // A page the app may never see and that was edited while private is
        // not mentioned at all (no existence signal).
        let before = after.value["next_cursor"].as_str().unwrap().to_owned();
        ws.rename_page(secret.id, "Still secret").unwrap();
        let more = call(&mut ws, &app, "changes_since", json!({"since": before})).unwrap();
        assert!(more.value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["id"] != secret.id.to_string()));
    }

    #[test]
    fn the_feed_only_reports_pages_the_app_may_see() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let inside = ws.create_page("Inside", None, Some(school.id)).unwrap();
        let outside = ws.create_page("Outside", None, None).unwrap();
        let app = app_with(AppScopes {
            subtrees: BTreeSet::from([school.id]),
            ..Default::default()
        });

        let out = call(&mut ws, &app, "changes_since", json!({"limit": 50})).unwrap();
        let ids: HashSet<&str> = out.value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| change["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(school.id.to_string().as_str()));
        assert!(ids.contains(inside.id.to_string().as_str()));
        assert!(
            !ids.contains(outside.id.to_string().as_str()),
            "a page outside the app's subtree was named"
        );
    }

    #[test]
    fn a_page_private_and_trashed_between_polls_is_reported_removed() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let app = app_with(AppScopes::life_read());
        let cursor = call(&mut ws, &app, "changes_since", json!({"limit": 50}))
            .unwrap()
            .value["next_cursor"]
            .as_str()
            .unwrap()
            .to_owned();

        // The app never polls in between: it never saw created or updated.
        let secret = ws.create_page("Secret", None, None).unwrap();
        ws.set_page_private(secret.id, true).unwrap();
        ws.trash_page(secret.id).unwrap();

        let after = call(
            &mut ws,
            &app,
            "changes_since",
            json!({"since": cursor, "limit": 50}),
        )
        .unwrap();
        let own: Vec<&Value> = after.value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|change| change["id"] == secret.id.to_string())
            .collect();
        assert_eq!(own.len(), 1);
        assert_eq!(
            own[0]["kind"], "removed",
            "an id the app never saw is still safe to report as removed"
        );
    }

    #[test]
    fn the_feed_paginates_and_refuses_a_bad_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        for n in 0..3 {
            ws.create_page(&format!("Page {n}"), None, None).unwrap();
        }
        let app = app_with(AppScopes::life_read());
        let first = call(&mut ws, &app, "changes_since", json!({"limit": 2})).unwrap();
        assert_eq!(first.value["changes"].as_array().unwrap().len(), 2);
        assert_eq!(first.value["has_more"], true);
        let cursor = first.value["next_cursor"].as_str().unwrap().to_owned();
        let rest = call(
            &mut ws,
            &app,
            "changes_since",
            json!({"since": cursor, "limit": 2}),
        )
        .unwrap();
        assert_eq!(rest.value["changes"].as_array().unwrap().len(), 1);
        assert_eq!(rest.value["has_more"], false);

        let error = call(
            &mut ws,
            &app,
            "changes_since",
            json!({"since": "yesterday"}),
        )
        .unwrap_err();
        assert_eq!(error.code, DoorErrorCode::InvalidInput);
    }

    #[test]
    fn the_semantic_tool_needs_its_own_scope_and_is_registered() {
        let tool = super::super::registry::find("semantic_search").unwrap();
        assert_eq!(tool.scope, SEMANTIC_READ);
        assert_eq!(tool.section, Section::Semantic);
        assert!(!tool.writes);
        let feed = super::super::registry::find("changes_since").unwrap();
        assert_eq!(feed.scope, LIFE_READ);
        // The route list is well formed and both routes exist.
        let paths: HashSet<&str> = routes().iter().map(|route| route.path).collect();
        assert!(paths.contains("/semantic_search"));
        assert!(paths.contains("/changes"));
    }
}
