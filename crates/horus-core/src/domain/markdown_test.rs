//! The comparison that keeps the two Markdown converters honest.
//!
//! `fixtures/markdown/` holds a Tiptap JSON document per case and the Markdown
//! it must become. A vitest converts the JSON with `lib/markdown.ts` and a Rust
//! test (here) converts the same fixtures with [`super::markdown`]; both write
//! against the same committed `.md` files, so any divergence fails CI.
//!
//! The Rust side goes through the real Yjs encoding: each fixture is written
//! into a `yrs` document with the same element names and attribute shapes the
//! editor produces, then read back with the production converter.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value as Json;
use uuid::Uuid;
use yrs::types::xml::{XmlElementPrelim, XmlTextPrelim};
use yrs::updates::decoder::Decode;
use yrs::{Any, Doc, ReadTxn, Text, Transact, Update, Xml, XmlFragment};

use super::markdown::{
    self, markdown_to_page, page_markdown, page_plain_text, MarkdownOptions, FRAGMENT,
};
use yrs::StateVector;

/// The `fixtures/markdown` folder, from this crate's place in it.
fn fixtures_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/markdown")
        .canonicalize()
        .expect("fixtures/markdown must exist")
}

struct Fixture {
    title: String,
    pages: BTreeMap<String, String>,
    documents: BTreeMap<String, String>,
    events: BTreeMap<String, String>,
    doc: Json,
}

fn load(name: &str) -> Fixture {
    let path = fixtures_dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let json: Json = serde_json::from_str(&text).expect("fixture is JSON");
    Fixture {
        title: json["title"].as_str().unwrap_or("").to_owned(),
        pages: json["pages"]
            .as_object()
            .map(|pages| {
                pages
                    .iter()
                    .map(|(id, title)| (id.clone(), title.as_str().unwrap_or("").to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        documents: json["documents"]
            .as_object()
            .map(|documents| {
                documents
                    .iter()
                    .map(|(id, name)| (id.clone(), name.as_str().unwrap_or("").to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        events: json["events"]
            .as_object()
            .map(|events| {
                events
                    .iter()
                    .map(|(id, title)| (id.clone(), title.as_str().unwrap_or("").to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        doc: json["doc"].clone(),
    }
}

fn names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixtures_dir())
        .expect("fixtures/markdown must be readable")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .map(|name| name.trim_end_matches(".json").to_owned())
        .collect();
    names.sort();
    names
}

/// The mark's attribute map, from the JSON.
fn mark_attrs(mark: &Json) -> HashMap<String, Any> {
    let mut attrs = HashMap::new();
    if let Some(map) = mark.get("attrs").and_then(Json::as_object) {
        for (key, value) in map {
            if let Some(text) = value.as_str() {
                attrs.insert(key.clone(), Any::from(text.to_owned()));
            }
        }
    }
    attrs
}

/// Write one Tiptap JSON node the way y-prosemirror does: an XML element for a
/// node, and a text node holding a delta for its text runs.
fn write_node<P: XmlFragment>(parent: &P, txn: &mut yrs::TransactionMut, node: &Json) {
    let kind = node["type"].as_str().unwrap_or("");
    if kind == "text" {
        return;
    }
    if kind == "hardBreak" {
        parent.push_back(txn, XmlElementPrelim::empty("hardBreak"));
        return;
    }
    let element = parent.push_back(txn, XmlElementPrelim::empty(kind));
    if let Some(attrs) = node.get("attrs").and_then(Json::as_object) {
        for (key, value) in attrs {
            match value {
                Json::String(text) => {
                    element.insert_attribute(txn, key.clone(), text.clone());
                }
                Json::Bool(flag) => {
                    element.insert_attribute(txn, key.clone(), *flag);
                }
                Json::Number(number) => {
                    if let Some(n) = number.as_i64() {
                        element.insert_attribute(txn, key.clone(), n);
                    }
                }
                _ => {}
            }
        }
    }
    let Some(children) = node.get("content").and_then(Json::as_array) else {
        return;
    };
    // Consecutive text runs share one text node, as the editor writes them;
    // each run keeps its own marks through the delta.
    let mut pending: Vec<Json> = Vec::new();
    let flush =
        |runs: &mut Vec<Json>, element: &yrs::XmlElementRef, txn: &mut yrs::TransactionMut| {
            if runs.is_empty() {
                return;
            }
            let text = element.push_back(txn, XmlTextPrelim::new(""));
            let mut at: u32 = 0;
            for run in runs.iter() {
                let chunk = run["text"].as_str().unwrap_or("");
                if chunk.is_empty() {
                    continue;
                }
                let mut attrs: yrs::types::Attrs = yrs::types::Attrs::new();
                if let Some(list) = run["marks"].as_array() {
                    for mark in list {
                        let name = mark["type"].as_str().unwrap_or("");
                        attrs.insert(name.into(), Any::Map(std::sync::Arc::new(mark_attrs(mark))));
                    }
                }
                // `apply_delta` sets the attributes of a run without formatting
                // text already in the node, which is the shape the editor stores.
                // A retain carries the cursor over the runs written before it.
                let mut delta = Vec::new();
                if at > 0 {
                    delta.push(yrs::types::Delta::Retain(at, None));
                }
                delta.push(yrs::types::Delta::Inserted(
                    yrs::In::from(chunk.to_owned()),
                    (!attrs.is_empty()).then(|| Box::new(attrs)),
                ));
                text.apply_delta(txn, delta);
                at += chunk.chars().count() as u32;
            }
            runs.clear();
        };
    for child in children {
        if child["type"].as_str() == Some("text") {
            pending.push(child.clone());
            continue;
        }
        flush(&mut pending, &element, txn);
        write_node(&element, txn, child);
    }
    flush(&mut pending, &element, txn);
}

/// A fixture as the Yjs state the converter reads.
fn to_state(fixture: &Fixture) -> Vec<u8> {
    let doc = Doc::new();
    {
        let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
        let mut txn = doc.transact_mut();
        if let Some(children) = fixture.doc.get("content").and_then(Json::as_array) {
            for child in children {
                write_node(&fragment, &mut txn, child);
            }
        }
    }
    let txn = doc.transact();
    txn.encode_state_as_update_v1(&StateVector::default())
}

fn titles(fixture: &Fixture) -> impl Fn(Uuid) -> Option<String> + '_ {
    move |id: Uuid| fixture.pages.get(&id.to_string()).cloned()
}

fn document_titles(fixture: &Fixture) -> impl Fn(Uuid) -> Option<String> + '_ {
    move |id: Uuid| fixture.documents.get(&id.to_string()).cloned()
}

fn event_titles(fixture: &Fixture) -> impl Fn(Uuid) -> Option<String> + '_ {
    move |id: Uuid| fixture.events.get(&id.to_string()).cloned()
}

#[test]
fn every_fixture_exports_the_same_markdown_as_the_typescript_converter() {
    let names = names();
    assert!(names.len() >= 5, "expected the shared fixtures: {names:?}");
    for name in names {
        let fixture = load(&name);
        let expected = std::fs::read_to_string(fixtures_dir().join(format!("{name}.md")))
            .unwrap_or_else(|e| panic!("cannot read {name}.md: {e}"));
        let state = to_state(&fixture);
        let titles = titles(&fixture);
        let document_titles = document_titles(&fixture);
        let event_titles = event_titles(&fixture);
        let options = MarkdownOptions {
            titles: Some(&titles),
            document_titles: Some(&document_titles),
            event_titles: Some(&event_titles),
            ..MarkdownOptions::default()
        };
        let markdown = page_markdown(&fixture.title, &state, &options).unwrap();
        assert_eq!(markdown, expected, "fixture {name} diverged");
    }
}

#[test]
fn the_body_export_leaves_the_title_out() {
    let fixture = load("marks");
    let state = to_state(&fixture);
    let titles = titles(&fixture);
    let document_titles = document_titles(&fixture);
    let event_titles = event_titles(&fixture);
    let options = MarkdownOptions {
        titles: Some(&titles),
        document_titles: Some(&document_titles),
        event_titles: Some(&event_titles),
        ..MarkdownOptions::default()
    };
    let body = markdown::page_to_markdown(&state, &options).unwrap();
    let page = page_markdown(&fixture.title, &state, &options).unwrap();
    assert!(!body.starts_with("# Marks"));
    assert!(page.starts_with("# Marks\n\n"));
    assert!(page.ends_with(&format!("{body}\n")));
}

#[test]
fn plain_text_keeps_the_words_without_the_markdown() {
    let fixture = load("everything");
    let state = to_state(&fixture);
    let text = page_plain_text(&state, &MarkdownOptions::default()).unwrap();
    for word in [
        "colorimeter",
        "cuvettes",
        "Calibrate",
        "absorbance",
        "First line",
    ] {
        assert!(text.contains(word), "plain text lost {word:?}: {text:?}");
    }
    // None of the structure comes along. (`**` is left out of this list: it
    // can be genuine text, as in a Python square.)
    for markdown in ["==", "| ---", "```", "[[", "](", "> **"] {
        assert!(
            !text.contains(markdown),
            "plain text kept markdown {markdown:?}: {text:?}"
        );
    }
}

/// The round trip the roadmap asks for: Markdown to a page and back is stable.
#[test]
fn markdown_survives_a_round_trip_through_a_page() {
    for name in names() {
        let fixture = load(&name);
        let expected = std::fs::read_to_string(fixtures_dir().join(format!("{name}.md"))).unwrap();
        // The page body is what a round trip can carry: the title has its own
        // heading, which the editor does not keep in the body.
        let body = expected
            .strip_prefix(&format!("# {}\n", page_title(&fixture)))
            .map(|rest| rest.trim_start_matches('\n').to_owned())
            .unwrap_or_else(|| expected.clone());
        if body.trim().is_empty() {
            continue;
        }
        let pages: BTreeMap<String, Uuid> = fixture
            .pages
            .iter()
            .map(|(id, title)| (title.clone(), Uuid::parse_str(id).unwrap()))
            .collect();
        let resolve = |target: &str| pages.get(target).copied();
        let state = markdown_to_page(&body, &resolve).unwrap();

        let titles = titles(&fixture);
        let document_titles = document_titles(&fixture);
        let options = MarkdownOptions {
            titles: Some(&titles),
            document_titles: Some(&document_titles),
            ..MarkdownOptions::default()
        };
        let again = markdown::page_to_markdown(&state, &options).unwrap();
        assert_eq!(
            again.trim(),
            body.trim(),
            "fixture {name} did not survive the round trip"
        );
    }
}

fn page_title(fixture: &Fixture) -> &str {
    if fixture.title.trim().is_empty() {
        "Untitled"
    } else {
        &fixture.title
    }
}

#[test]
fn math_round_trips_and_keeps_prices_as_text() {
    let body = "Inline $E = mc^2$ and more.\n\n$$\n\\frac{a}{b} = c\n$$";
    let state = markdown_to_page(body, &|_| None).unwrap();
    let again = markdown::page_to_markdown(&state, &MarkdownOptions::default()).unwrap();
    assert_eq!(again, body);

    // A dollar that does not wrap an equation stays a dollar, and is escaped
    // on the way out so it cannot re-import as math.
    let prices = markdown_to_page("It costs $5 and $10, or \\$20.", &|_| None).unwrap();
    let text = page_plain_text(&prices, &MarkdownOptions::default()).unwrap();
    assert!(text.contains("$5"), "{text:?}");
    assert!(!text.contains("math"), "{text:?}");
    let exported = markdown::page_to_markdown(&prices, &MarkdownOptions::default()).unwrap();
    assert_eq!(exported, "It costs \\$5 and \\$10, or \\$20.");
    // The escaped form is a stable round trip.
    let again = markdown_to_page(&exported, &|_| None).unwrap();
    assert_eq!(
        markdown::page_to_markdown(&again, &MarkdownOptions::default()).unwrap(),
        exported
    );
}

/// The written document must be one the editor can open: every node named as
/// the schema names it, every mark as the schema knows it.
#[test]
fn a_written_page_uses_the_editors_node_and_mark_names() {
    let markdown =
        "# Title\n\nA **bold** and *italic* line with `code`.\n\n> **NOTE**\n>\n> Note body\n";
    let state = markdown_to_page(markdown, &|_| None).unwrap();
    let doc = Doc::new();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    {
        let mut txn = doc.transact_mut();
        txn.apply_update(Update::decode_v1(&state).unwrap())
            .unwrap();
    }
    let txn = doc.transact();
    let tags: Vec<String> = fragment
        .children(&txn)
        .map(|child| match child {
            yrs::XmlOut::Element(element) => element.tag().to_string(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(tags, ["heading", "paragraph", "callout"]);

    // A page link keeps its target.
    let id = Uuid::now_v7();
    let with_link = markdown_to_page("See [[Target]].", &|target| {
        (target == "Target").then_some(id)
    })
    .unwrap();
    let titles = |page: Uuid| (page == id).then(|| "Target".to_owned());
    let exported =
        markdown::page_to_markdown(&with_link, &MarkdownOptions::titles(&titles)).unwrap();
    assert_eq!(exported, "See [[Target]].");
}

/// The two methods other parts call, exercised through a real vault.
#[test]
fn a_page_is_read_as_markdown_and_plain_text() {
    use crate::vault::KdfParams;
    use secrecy::SecretString;

    let dir = tempfile::tempdir().unwrap();
    let pass = SecretString::from("correct horse battery".to_owned());
    let mut workspace =
        crate::domain::Workspace::create_with_params(dir.path(), &pass, KdfParams::OWASP_MIN)
            .unwrap();

    let target = workspace.create_page("Chemistry IA", None, None).unwrap();
    let page = workspace.create_page("Plan", None, None).unwrap();
    let state = markdown_to_page(
        "# Method\n\nUse a **colorimeter** and see [[Chemistry IA]].\n",
        &|label| (label == "Chemistry IA").then_some(target.id),
    )
    .unwrap();
    workspace.append_update(page.id, &state).unwrap();

    let titles = |id: Uuid| {
        workspace
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == id)
            .map(|candidate| candidate.title)
    };
    let markdown = workspace.page_markdown(page.id, &titles).unwrap();
    assert_eq!(
        markdown,
        "# Plan\n\n# Method\n\nUse a **colorimeter** and see [[Chemistry IA]].\n"
    );
    assert_eq!(
        workspace.page_plain_text(page.id).unwrap(),
        "Method\nUse a colorimeter and see Chemistry IA."
    );
}
