//! The Life tools: search, the page tree, one page's links, and (from slice
//! 1.3) a page as Markdown.
//!
//! Every handler returns only what [`super::context::DoorContext`] allows: the
//! filter happens on the way out, so a private page or an out-of-scope subtree
//! never leaves this module even if the query would have matched it.

use serde_json::{json, Value};
use uuid::Uuid;

use super::context::DoorContext;
use super::error::{DoorError, DoorResult};
use super::registry::{
    page_argument, string_argument, HttpMethod, HttpRoute, Section, Tool, ToolOutput,
};
use super::scopes::LIFE_READ;

/// A page as the door shows it. Deliberately smaller than the vault's row: no
/// project ids, no hlc, nothing an app cannot use.
fn page_json(page: &crate::domain::PageSummary) -> Value {
    json!({
        "id": page.id.to_string(),
        "title": page.title,
        "parent_id": page.parent_id.map(|id| id.to_string()),
        "created_at": page.created_at,
        "updated_at": page.updated_at,
        "collection_id": page.collection_id.map(|id| id.to_string()),
    })
}

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Words to look for in page titles and text. Every word must appear."
            }
        },
        "required": ["query"],
        "additionalProperties": false
    })
}

/// Full-text search over the vault's existing index.
fn search(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let query = string_argument(&input, "query")?;
    let (hits, hidden_titles) = {
        let mut ws = ctx.workspace();
        let hits = ws.search(query).map_err(DoorError::from)?;
        // The index stores a link's label as text of the linking page. That
        // label is the target's title when the link was made, so a snippet can
        // disclose a page this app may not see. Collect those titles so the
        // snippet can be redacted the same way `get_page` hides such a link.
        let titles = ws.list_pages().map_err(DoorError::from)?;
        let mut hidden: Vec<String> = titles
            .iter()
            .filter(|page| !ctx.can_read_page(page.id))
            .map(|page| page.title.trim().to_owned())
            .filter(|title| title.chars().count() >= 3)
            .collect();
        // A document name can appear in a page as a `[[link]]` label. A
        // document this app may not read is hidden the same way a page is.
        hidden.extend(
            ws.all_documents()
                .map_err(DoorError::from)?
                .into_iter()
                .filter(|document| !ctx.can_read_document(document.id))
                .map(|document| document.name.trim().to_owned())
                .filter(|name| name.chars().count() >= 3),
        );
        (hits, hidden)
    };
    let hits: Vec<_> = hits
        .into_iter()
        .filter(|hit| ctx.can_read_page(hit.page.id))
        .collect();
    let value: Vec<Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "id": hit.page.id.to_string(),
                "title": hit.page.title,
                "snippet": redact_titles(&snippet_text(&hit.snippet), &hidden_titles),
            })
        })
        .collect();
    Ok(ToolOutput::new(Value::Array(value)))
}

/// Replace every occurrence of a hidden page's title with the neutral
/// placeholder, longest title first so a title inside another title is handled.
/// Case-insensitive, because the index matches without case.
///
/// It scans the text's own characters rather than a lower-cased copy, so a
/// title in a script whose lowercase changes length can never misalign the
/// result or panic on a byte boundary.
pub(crate) fn redact_titles(text: &str, hidden_titles: &[String]) -> String {
    // Longest first, so a longer title wins over a shorter one at the same spot.
    let mut needles: Vec<String> = hidden_titles
        .iter()
        .map(|title| title.trim().to_lowercase())
        .filter(|needle| !needle.is_empty())
        .collect();
    needles.sort_by_key(|needle| std::cmp::Reverse(needle.chars().count()));
    if needles.is_empty() {
        return text.to_owned();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let mut matched = None;
        for needle in &needles {
            let width = needle.chars().count();
            if at + width > chars.len() {
                continue;
            }
            let candidate: String = chars[at..at + width].iter().collect();
            if candidate.to_lowercase() == *needle {
                matched = Some(width);
                break;
            }
        }
        match matched {
            Some(width) => {
                out.push_str(crate::domain::HIDDEN_PAGE_TEXT);
                at += width;
            }
            None => {
                out.push(chars[at]);
                at += 1;
            }
        }
    }
    out
}

/// The index marks matches with U+0002 … U+0003 for the UI. A door client
/// wants plain text, so the marks become nothing and the words stay.
fn snippet_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\u{2}' | '\u{3}'))
        .collect()
}

fn list_pages_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "parent_id": {
                "type": ["string", "null"],
                "description": "Only the pages directly inside this page. Leave out or null for the top level."
            }
        },
        "additionalProperties": false
    })
}

/// The page tree, one level at a time: the top level by default, or the direct
/// children of `parent_id`.
fn list_pages(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let parent = match input.get("parent_id") {
        None | Some(Value::Null) => None,
        Some(_) => Some(page_argument(&input, "parent_id")?),
    };
    // A parent the app may not see has no visible children, and saying so with
    // `not_found` keeps the existence of the subtree quiet.
    if let Some(parent) = parent {
        ctx.require_page(parent)?;
    }
    let pages = {
        let ws = ctx.workspace();
        ws.list_pages().map_err(DoorError::from)?
    };
    let pages: Vec<_> = pages
        .into_iter()
        .filter(|page| page.parent_id == parent)
        .filter(|page| ctx.can_read_page(page.id))
        .collect();
    Ok(ToolOutput::new(Value::Array(
        pages.iter().map(page_json).collect(),
    )))
}

fn page_links_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "description": "The page's id, as `search` and `list_pages` return it."
            }
        },
        "required": ["id"],
        "additionalProperties": false
    })
}

/// A page's links out, its backlinks and its tags. Every page named in the
/// answer is one the app may see.
fn page_links(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let id = page_argument(&input, "id")?;
    ctx.require_page(id)?;
    let (links, backlinks) = {
        let mut ws = ctx.workspace();
        // The extracted links live in `page_links`; the graph exposes them
        // together with the tags, and backlinks has its own query.
        let graph = ws.page_graph().map_err(DoorError::from)?;
        let backlinks = ws.backlinks(id).map_err(DoorError::from)?;
        let links: Vec<Uuid> = graph
            .links
            .into_iter()
            .filter(|(source, _)| *source == id)
            .map(|(_, target)| target)
            .collect();
        (links, backlinks)
    };
    let titles = {
        let ws = ctx.workspace();
        ws.list_pages().map_err(DoorError::from)?
    };
    let title_of = |page_id: Uuid| {
        titles
            .iter()
            .find(|page| page.id == page_id)
            .map(|page| page.title.clone())
            .unwrap_or_default()
    };
    // A link points at another page; hide the ones the app may not see.
    let links: Vec<Value> = links
        .into_iter()
        .filter(|target| ctx.can_read_page(*target))
        .map(|target| json!({ "id": target.to_string(), "title": title_of(target) }))
        .collect();
    let backlinks = ctx.filter_pages(backlinks, |page| page.id);
    let tags = ctx.tags_of(id);
    Ok(ToolOutput::new(json!({
        "id": id.to_string(),
        "links": links,
        "backlinks": backlinks.iter().map(page_json).collect::<Vec<_>>(),
        "tags": tags,
    })))
}

fn get_page_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "description": "The page's id, as `search` and `list_pages` return it."
            }
        },
        "required": ["id"],
        "additionalProperties": false
    })
}

/// One page as Markdown and as plain text, with where it sits and when it
/// changed. Links render as `[[Title]]`, exactly as a Markdown export does, so a
/// client reads the same doc it would get from Horus itself. A link to a page
/// this app may not see renders as `[[Private page]]`: the stored label is that
/// page's title when the link was made, so it never appears.
fn get_page(ctx: &DoorContext, input: Value) -> DoorResult<ToolOutput> {
    let id = page_argument(&input, "id")?;
    // A trashed, purged or unknown page is not_found, before any content reads.
    ctx.require_page(id)?;
    let (page, markdown, text) = {
        let ws = ctx.workspace();
        let loaded = ws.load_page(id).map_err(DoorError::from)?;
        let page = loaded.page.clone();
        // Resolve `[[links]]` to their titles, but only to pages this app may
        // see. The visibility check is passed to the converter too, so a link to
        // a page it refuses is named by a placeholder, never its stored label.
        let titles = ws.list_pages().map_err(DoorError::from)?;
        let lookup = |target: Uuid| -> Option<String> {
            if !ctx.can_read_page(target) {
                return None;
            }
            titles
                .iter()
                .find(|candidate| candidate.id == target)
                .map(|candidate| candidate.title.clone())
        };
        let visible = |target: Uuid| ctx.can_read_page(target);
        let documents = ws.document_titles().map_err(DoorError::from)?;
        let document_lookup = |target: Uuid| -> Option<String> {
            if !ctx.can_read_document(target) {
                return None;
            }
            documents.get(&target).cloned()
        };
        let document_visible = |target: Uuid| ctx.can_read_document(target);
        let markdown = ws
            .page_markdown_visible(id, &lookup, &visible, &document_lookup, &document_visible)
            .map_err(DoorError::from)?;
        let text = ws
            .page_plain_text_visible(id, &visible, &document_lookup, &document_visible)
            .map_err(DoorError::from)?;
        (page, markdown, text)
    };
    Ok(ToolOutput::new(json!({
        "id": page.id.to_string(),
        "title": page.title,
        "parent_id": page.parent_id.map(|parent| parent.to_string()),
        "updated_at": page.updated_at,
        "markdown": markdown,
        "text": text,
    })))
}

/// The Life tools. One entry per question; the registry lists them all.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "search",
            description: "Search Life by words in page titles and text. Returns the matching pages, best first, each with a short snippet.",
            input_schema: search_schema,
            scope: LIFE_READ,
            section: Section::Life,
            writes: false,
            handler: crate::door::registry::Handler::Vault(search),
        },
        Tool {
            name: "list_pages",
            description: "List Life pages one level at a time: the top level by default, or the pages directly inside `parent_id`.",
            input_schema: list_pages_schema,
            scope: LIFE_READ,
            section: Section::Life,
            writes: false,
            handler: crate::door::registry::Handler::Vault(list_pages),
        },
        Tool {
            name: "page_links",
            description: "The links on a page, the pages linking to it, and its tags.",
            input_schema: page_links_schema,
            scope: LIFE_READ,
            section: Section::Life,
            writes: false,
            handler: crate::door::registry::Handler::Vault(page_links),
        },
        Tool {
            name: "get_page",
            description: "One page as Markdown and plain text, with its title, parent and updated time.",
            input_schema: get_page_schema,
            scope: LIFE_READ,
            section: Section::Life,
            writes: false,
            handler: crate::door::registry::Handler::Vault(get_page),
        },
    ]
}

/// The friendly HTTP routes for the Life tools. The transport turns these into
/// handlers with no tool-specific code.
pub fn routes() -> Vec<HttpRoute> {
    vec![
        HttpRoute {
            method: HttpMethod::Get,
            path: "/search",
            tool: "search",
            query_aliases: &[("q", "query")],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/pages",
            tool: "list_pages",
            query_aliases: &[("parent", "parent_id")],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/pages/{id}/links",
            tool: "page_links",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/pages/{id}",
            tool: "get_page",
            query_aliases: &[],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::door::apps::App;
    use crate::door::visibility::Visibility;
    use crate::door::{apps, AppScopes};
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
    use std::path::Path;
    use yrs::{Doc, ReadTxn, Transact};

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
            name: "Claude".into(),
            token_hint: "horus_x".into(),
            scopes,
            cloud_allowed: false,
            created_at: 0,
            last_used_at: None,
            revoked_at: None,
        }
    }

    /// A paragraph with text, the way the editor writes it: a `paragraph`
    /// element in the "default" fragment, holding a text node.
    fn insert_paragraph(ws: &mut Workspace, page: Uuid, text: &str) {
        insert_paragraphs(ws, page, &[(text, &[])]);
    }

    /// Paragraphs of (text, linked page ids), matching `domain::index`'s
    /// reading of the editor document.
    fn insert_paragraphs(ws: &mut Workspace, page: Uuid, paragraphs: &[(&str, &[Uuid])]) {
        use std::collections::HashMap;
        use yrs::{Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            for (text, links) in paragraphs {
                let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                paragraph.push_back(&mut txn, XmlTextPrelim::new(*text));
                for target in *links {
                    let attrs: HashMap<&str, String> = HashMap::from([
                        ("pageId", target.to_string()),
                        ("label", "Linked".to_owned()),
                    ]);
                    let element =
                        paragraph.push_back(&mut txn, XmlElementPrelim::empty("pageLink"));
                    for (key, value) in attrs {
                        element.insert_attribute(&mut txn, key, value);
                    }
                }
            }
        }
        let update = doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page, &update).unwrap();
    }

    /// Run a handler the way the door does: same app, same visibility load.
    fn call(ws: &mut Workspace, app: &App, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let visibility = Visibility::load(ws.store().conn(), app.scopes.clone()).unwrap();
        let ctx = DoorContext::new(app, ws, visibility);
        let tool = tools().into_iter().find(|t| t.name == tool).unwrap();
        match tool.handler {
            crate::door::registry::Handler::Vault(handler) => handler(&ctx, input),
            crate::door::registry::Handler::Projects(_) => {
                unreachable!("life has no Projects tool")
            }
        }
    }

    /// A page whose body links to `target`, with the link's stored label set to
    /// `label` exactly as the editor would have written it at link time.
    fn page_linking_to(ws: &mut Workspace, title: &str, target: Uuid, label: &str) -> Uuid {
        use std::collections::HashMap;
        use yrs::{Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};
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

    #[test]
    fn search_returns_matching_pages_with_plain_snippets() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let chem = ws.create_page("Chemistry IA", None, None).unwrap();
        insert_paragraph(&mut ws, chem.id, "the colorimeter measured absorbance");
        let app = app_with(AppScopes::life_read());

        let out = call(&mut ws, &app, "search", json!({ "query": "colorimeter" })).unwrap();
        let items = out.value.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], chem.id.to_string());
        let snippet = items[0]["snippet"].as_str().unwrap();
        assert!(snippet.contains("colorimeter"), "{snippet}");
        assert!(!snippet.contains('\u{2}'), "the UI markers are stripped");
    }

    #[test]
    fn list_pages_walks_one_level_and_respects_privacy() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let chem = ws.create_page("Chem", None, Some(school.id)).unwrap();
        let journal = ws.create_page("Journal", None, None).unwrap();
        ws.create_page("Secret", None, Some(journal.id)).unwrap();
        ws.set_page_private(journal.id, true).unwrap();
        let app = app_with(AppScopes::life_read());

        let top = call(&mut ws, &app, "list_pages", json!({})).unwrap();
        let titles: Vec<&str> = top
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["School"], "the private top-level page is hidden");

        let children = call(
            &mut ws,
            &app,
            "list_pages",
            json!({ "parent_id": school.id }),
        )
        .unwrap();
        assert_eq!(
            children.value.as_array().unwrap()[0]["id"],
            chem.id.to_string()
        );

        // A private parent is not even a valid place to ask about.
        let error = call(
            &mut ws,
            &app,
            "list_pages",
            json!({ "parent_id": journal.id }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
    }

    #[test]
    fn page_links_hides_private_targets_and_backlinks() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let source = ws.create_page("Source", None, None).unwrap();
        let target = ws.create_page("Target", None, None).unwrap();
        let secret = ws.create_page("Secret", None, None).unwrap();
        insert_paragraphs(
            &mut ws,
            source.id,
            &[("see", &[target.id, secret.id]), ("#school", &[])],
        );
        // A backlink from a private page must not show either.
        let private_source = ws.create_page("Private source", None, None).unwrap();
        insert_paragraphs(&mut ws, private_source.id, &[("see", &[target.id])]);
        ws.set_page_private(private_source.id, true).unwrap();
        let app = app_with(AppScopes::life_read());

        // Refresh the index so links and tags exist for this app too.
        ws.refresh_index().unwrap();

        // The linking page's outbound links: both targets are visible.
        let out = call(&mut ws, &app, "page_links", json!({ "id": source.id })).unwrap();
        let ids: Vec<&str> = out.value["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&target.id.to_string().as_str()), "{ids:?}");
        assert!(ids.contains(&secret.id.to_string().as_str()), "{ids:?}");

        // Marking the linked page private hides it from the source's links.
        ws.set_page_private(secret.id, true).unwrap();
        let out = call(&mut ws, &app, "page_links", json!({ "id": source.id })).unwrap();
        let ids: Vec<&str> = out.value["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, [target.id.to_string().as_str()]);

        // And the backlinks of the target: the private source is hidden.
        let out = call(&mut ws, &app, "page_links", json!({ "id": target.id })).unwrap();
        let backlink_titles: Vec<&str> = out.value["backlinks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["title"].as_str().unwrap())
            .collect();
        assert_eq!(
            backlink_titles,
            ["Source"],
            "the private backlink is hidden"
        );
        let tags: Vec<&str> = out.value["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap())
            .collect();
        assert!(tags.is_empty(), "target has no tags of its own");
    }

    /// A page whose body links to a document, with the stored label.
    fn page_linking_document(ws: &mut Workspace, title: &str, document: Uuid, label: &str) -> Uuid {
        use std::collections::HashMap;
        use yrs::{Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let page = ws.create_page(title, None, None).unwrap();
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new("Draft in "));
            let attrs: HashMap<&str, String> = HashMap::from([
                ("pageId", String::new()),
                ("documentId", document.to_string()),
                ("label", label.to_owned()),
            ]);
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

    #[test]
    fn a_private_document_is_never_named_by_a_life_tool() {
        use crate::domain::HIDDEN_DOCUMENT_TEXT;
        use std::io::Cursor;

        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = ws
            .import_document(
                &mut Cursor::new(b"secret bytes".to_vec()),
                "Secret diary.pdf",
                None,
            )
            .unwrap();
        ws.set_document_private(secret.id, true).unwrap();
        let page = page_linking_document(&mut ws, "Reading list", secret.id, "Secret diary.pdf");
        ws.refresh_index().unwrap();

        // A Life app has no documents scope at all, so the link is hidden.
        let app = app_with(AppScopes::life_read());
        let out = call(&mut ws, &app, "get_page", json!({"id": page})).unwrap();
        let markdown = out.value["markdown"].as_str().unwrap();
        let text = out.value["text"].as_str().unwrap();
        assert!(!markdown.contains("Secret diary.pdf"), "{markdown}");
        assert!(!text.contains("Secret diary.pdf"), "{text}");
        assert!(markdown.contains(HIDDEN_DOCUMENT_TEXT), "{markdown}");

        // The stored label is indexed as text of the page; a snippet must not
        // pass it on either.
        let hits = call(&mut ws, &app, "search", json!({"query": "Secret diary"})).unwrap();
        for hit in hits.value.as_array().unwrap() {
            let snippet = hit["snippet"].as_str().unwrap();
            assert!(!snippet.contains("Secret diary.pdf"), "{snippet}");
        }

        // An app that may read documents still cannot name a Private one.
        let documents = app_with(AppScopes {
            sections: std::collections::BTreeSet::from([
                crate::door::scopes::LIFE_READ.to_owned(),
                crate::door::scopes::DOCUMENTS_READ.to_owned(),
            ]),
            ..Default::default()
        });
        let out = call(&mut ws, &documents, "get_page", json!({"id": page})).unwrap();
        assert!(!out.value["markdown"]
            .as_str()
            .unwrap()
            .contains("Secret diary.pdf"));
        assert!(out.value["markdown"]
            .as_str()
            .unwrap()
            .contains(HIDDEN_DOCUMENT_TEXT));
    }

    #[test]
    fn a_tag_scope_limits_search_results() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let tagged = ws.create_page("Tagged", None, None).unwrap();
        let other = ws.create_page("Other", None, None).unwrap();
        insert_paragraph(&mut ws, tagged.id, "shared word #chem");
        insert_paragraph(&mut ws, other.id, "shared word");
        ws.refresh_index().unwrap();
        let app = app_with(AppScopes {
            tags: BTreeSet::from(["chem".to_owned()]),
            ..Default::default()
        });

        let out = call(&mut ws, &app, "search", json!({ "query": "shared" })).unwrap();
        let ids: Vec<&str> = out
            .value
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, [tagged.id.to_string()]);
    }

    #[test]
    fn get_page_returns_markdown_and_plain_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("Chemistry IA", None, None).unwrap();
        insert_paragraphs(
            &mut ws,
            page.id,
            &[("The colorimeter measured absorbance", &[])],
        );
        let app = app_with(AppScopes::life_read());

        let out = call(&mut ws, &app, "get_page", json!({ "id": page.id })).unwrap();
        // A successful read of one page counts as one item in the access log.
        assert_eq!(out.item_count, 1);
        let value = &out.value;
        assert_eq!(value["id"], page.id.to_string());
        assert_eq!(value["title"], "Chemistry IA");
        assert_eq!(value["parent_id"], Value::Null);
        assert!(value["updated_at"].as_i64().unwrap_or(0) > 0);
        let markdown = value["markdown"].as_str().unwrap();
        assert!(markdown.starts_with("# Chemistry IA"), "{markdown}");
        assert!(
            markdown.contains("The colorimeter measured absorbance"),
            "{markdown}"
        );
        let text = value["text"].as_str().unwrap();
        assert!(
            text.contains("The colorimeter measured absorbance"),
            "{text}"
        );
        assert!(!text.contains('#'), "plain text has no Markdown: {text}");
    }

    #[test]
    fn get_page_never_names_a_page_the_app_may_not_see() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        // The private page's real title, and a public page that links to it.
        let secret = ws.create_page("Secret diary", None, None).unwrap();
        ws.set_page_private(secret.id, true).unwrap();
        // The stored label is the target's title when the link was made, which
        // is exactly what must not reach the app.
        let public = page_linking_to(&mut ws, "Reading list", secret.id, "Secret diary");

        let app = app_with(AppScopes::life_read());
        let out = call(&mut ws, &app, "get_page", json!({ "id": public })).unwrap();
        let markdown = out.value["markdown"].as_str().unwrap();
        let text = out.value["text"].as_str().unwrap();

        assert!(
            !markdown.contains("Secret diary"),
            "the private title leaked into Markdown: {markdown}"
        );
        assert!(
            !text.contains("Secret diary"),
            "the private title leaked into plain text: {text}"
        );
        // The link itself is still there, under the neutral placeholder.
        assert!(markdown.contains("[[Private page]]"), "{markdown}");
        assert!(text.contains("Private page"), "{text}");
    }

    #[test]
    fn redaction_handles_case_contained_titles_and_non_ascii() {
        // Case-insensitive, and the longer title wins at a shared start.
        let hidden = vec!["Secret diary".to_owned(), "Secret".to_owned()];
        assert_eq!(
            redact_titles("saw the SECRET DIARY and a secret note", &hidden),
            "saw the Private page and a Private page note"
        );
        // A non-ASCII title whose lowercase is the same length still works.
        let hidden = vec!["Ärger".to_owned()];
        assert_eq!(redact_titles("viel ärger", &hidden), "viel Private page");
        // Nothing hidden, or a title that does not appear, is left alone.
        assert_eq!(redact_titles("plain text", &[]), "plain text");
        assert_eq!(
            redact_titles("plain text", &["absent".to_owned()]),
            "plain text"
        );
    }

    #[test]
    fn search_snippets_never_name_a_page_the_app_may_not_see() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let secret = ws.create_page("Secret diary", None, None).unwrap();
        ws.set_page_private(secret.id, true).unwrap();
        // A public page links to the private one; its label lands in the index
        // as text of the public page.
        page_linking_to(&mut ws, "Reading list", secret.id, "Secret diary");
        ws.refresh_index().unwrap();

        let app = app_with(AppScopes::life_read());
        // Searching for the private title finds the public page only because
        // the label was indexed, but the snippet must not say the title.
        let out = call(&mut ws, &app, "search", json!({ "query": "Secret diary" })).unwrap();
        for hit in out.value.as_array().unwrap() {
            let snippet = hit["snippet"].as_str().unwrap();
            assert!(
                !snippet.contains("Secret diary"),
                "the private title leaked into the snippet: {snippet}"
            );
            assert_eq!(hit["title"], "Reading list");
        }
    }

    #[test]
    fn get_page_refuses_private_out_of_scope_and_trashed_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let journal = ws.create_page("Journal", None, None).unwrap();
        insert_paragraphs(&mut ws, journal.id, &[("secret words", &[])]);
        ws.set_page_private(journal.id, true).unwrap();
        let outside = ws.create_page("Outside", None, None).unwrap();
        insert_paragraphs(&mut ws, outside.id, &[("outside words", &[])]);
        let trashed = ws.create_page("Trashed", None, None).unwrap();
        ws.trash_page(trashed.id).unwrap();

        // A plain Life app may not read a Private page, whatever its body says.
        let plain = app_with(AppScopes::life_read());
        let error = call(&mut ws, &plain, "get_page", json!({ "id": journal.id })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);

        // Out of its subtree scope: refused, even without a Private mark.
        let scoped = app_with(AppScopes {
            subtrees: BTreeSet::from([school.id]),
            ..Default::default()
        });
        let error = call(&mut ws, &scoped, "get_page", json!({ "id": outside.id })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);

        // Trashed and unknown ids: refused.
        let error = call(&mut ws, &plain, "get_page", json!({ "id": trashed.id })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
        let error = call(&mut ws, &plain, "get_page", json!({ "id": Uuid::now_v7() })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
    }

    #[test]
    fn page_links_refuses_trashed_and_unknown_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let trashed = ws.create_page("Trashed", None, None).unwrap();
        ws.trash_page(trashed.id).unwrap();
        let app = app_with(AppScopes::life_read());

        let error = call(&mut ws, &app, "page_links", json!({ "id": trashed.id })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);

        let unknown = Uuid::now_v7();
        let error = call(&mut ws, &app, "page_links", json!({ "id": unknown })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);

        // list_pages with a trashed parent is refused too.
        let error = call(
            &mut ws,
            &app,
            "list_pages",
            json!({ "parent_id": trashed.id }),
        )
        .unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
    }

    #[test]
    fn a_subtree_scope_refuses_a_page_outside_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let outside = ws.create_page("Outside", None, None).unwrap();
        let app = app_with(AppScopes {
            subtrees: BTreeSet::from([school.id]),
            ..Default::default()
        });

        call(&mut ws, &app, "page_links", json!({ "id": school.id })).unwrap();
        let error = call(&mut ws, &app, "page_links", json!({ "id": outside.id })).unwrap_err();
        assert_eq!(error.code, crate::door::DoorErrorCode::NotFound);
    }

    #[test]
    fn the_registry_only_needs_the_scopes_an_app_holds() {
        // Every registered Life tool names the Life read scope, so a paired app
        // with only that scope can call all of them.
        for tool in tools() {
            assert_eq!(tool.scope, LIFE_READ, "{}", tool.name);
        }
        let _ = apps::active_count; // keep the import meaningful
    }
}
