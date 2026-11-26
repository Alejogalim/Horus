//! Search, page links and tags, all derived from page content.
//!
//! Rust reads the Yjs documents itself (the webview is not trusted to report
//! what a page contains). The index is refreshed lazily: a page is re-read
//! when its `updated_at` no longer matches the value it was indexed at.

use rusqlite::params;
use serde::Serialize;
use uuid::Uuid;
use yrs::types::text::YChange;
use yrs::updates::decoder::Decode;
use yrs::{Any, Doc, Out, ReadTxn, Text, Transact, Update, Xml, XmlFragment, XmlOut};

use super::{merge, parse_uuid, read_doc_parts, PageSummary, Workspace, PAGE_COLUMNS};
use crate::{Error, Result};

/// The Yjs fragment the editor (Tiptap's Collaboration extension) writes to.
const FRAGMENT: &str = "default";
/// Node type of a link to another page, with the target in `pageId`.
const PAGE_LINK: &str = "pageLink";
const MAX_TAG_CHARS: usize = 40;
pub const MAX_SEARCH_RESULTS: usize = 30;
/// Stale pages one refresh call indexes. A large vault is caught up over
/// several calls, each its own transaction, instead of one long write.
pub const INDEX_BATCH: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub page: PageSummary,
    /// A piece of the page around the match; matched words sit between
    /// U+0002 and U+0003 so the UI can mark them without parsing HTML.
    pub snippet: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PageGraph {
    /// (source page, target page), both live.
    pub links: Vec<(Uuid, Uuid)>,
    /// (page, tag).
    pub tags: Vec<(Uuid, String)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Extracted {
    pub text: String,
    pub links: Vec<Uuid>,
    pub events: Vec<Uuid>,
    pub tags: Vec<String>,
}

/// Read the text, page links and #tags out of a page's full Yjs state.
pub(super) fn extract(state: &[u8]) -> Result<Extracted> {
    let doc = Doc::new();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    {
        let update = Update::decode_v1(state)
            .map_err(|e| Error::Document(format!("stored state is corrupt: {e}")))?;
        doc.transact_mut()
            .apply_update(update)
            .map_err(|e| Error::Document(format!("cannot apply state: {e}")))?;
    }
    let txn = doc.transact();
    let mut out = Extracted::default();
    for child in fragment.children(&txn) {
        walk(&child, &txn, &mut out);
    }
    out.links.sort();
    out.links.dedup();
    out.events.sort();
    out.events.dedup();
    out.tags = tags_in(&out.text);
    Ok(out)
}

fn walk<T: ReadTxn>(node: &XmlOut, txn: &T, out: &mut Extracted) {
    match node {
        XmlOut::Text(text) => {
            for chunk in text.diff(txn, YChange::identity) {
                if let Out::Any(Any::String(s)) = chunk.insert {
                    out.text.push_str(&s);
                }
            }
        }
        XmlOut::Element(element) => {
            if element.tag().as_ref() == PAGE_LINK {
                if let Some(Out::Any(Any::String(id))) = element.get_attribute(txn, "pageId") {
                    if let Ok(id) = Uuid::parse_str(&id) {
                        out.links.push(id);
                    }
                }
                // A `[[event]]` link carries only the event's id.
                if let Some(Out::Any(Any::String(id))) = element.get_attribute(txn, "eventId") {
                    if let Ok(id) = Uuid::parse_str(&id) {
                        out.events.push(id);
                    }
                }
                if let Some(Out::Any(Any::String(label))) = element.get_attribute(txn, "label") {
                    // Spaces keep the label a word of its own.
                    out.text.push(' ');
                    out.text.push_str(&label);
                    out.text.push(' ');
                }
                return;
            }
            for child in element.children(txn) {
                walk(&child, txn, out);
            }
            // Blocks end a line, so words of neighbouring blocks stay apart.
            if !out.text.ends_with('\n') {
                out.text.push('\n');
            }
        }
        XmlOut::Fragment(fragment) => {
            for child in fragment.children(txn) {
                walk(&child, txn, out);
            }
        }
    }
}

/// `#tags` in `text`: a `#` at the start of a word, then a letter, then
/// letters, digits, `-` or `_`. Lower-cased, unique, in order of appearance.
fn tags_in(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut previous = ' ';
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '#' && !previous.is_alphanumeric() && previous != '#' {
            let mut tag = String::new();
            while let Some(&next) = chars.peek() {
                let ok = if tag.is_empty() {
                    next.is_alphabetic()
                } else {
                    next.is_alphanumeric() || next == '-' || next == '_'
                };
                if !ok || tag.chars().count() >= MAX_TAG_CHARS {
                    break;
                }
                tag.extend(next.to_lowercase());
                chars.next();
            }
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        previous = ch;
    }
    tags
}

/// Turn what the user typed into an FTS5 query: every word must appear, the
/// last one as a prefix. Quoting each word keeps FTS5 syntax out of reach.
pub(super) fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\""))
        .collect();
    if words.is_empty() {
        return None;
    }
    Some(format!("{}*", words.join(" ")))
}

impl Workspace {
    /// Bring the index up to date with the pages. Cheap when nothing changed.
    /// Runs one batch per transaction, so a search on a large vault lets the
    /// database go between batches instead of writing everything at once.
    pub fn refresh_index(&mut self) -> Result<()> {
        while self.refresh_index_batch()? == INDEX_BATCH {}
        Ok(())
    }

    /// Index at most [`INDEX_BATCH`] stale pages in one transaction and return
    /// how many were indexed (fewer than a full batch means the index is now
    /// up to date).
    pub fn refresh_index_batch(&mut self) -> Result<usize> {
        let stale: Vec<(String, String, i64)> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT p.id, p.title, p.updated_at FROM pages p
                 LEFT JOIN page_index i ON i.page_id = p.id
                 WHERE p.deleted_at IS NULL
                   AND (i.page_id IS NULL OR i.indexed_at <> p.updated_at)
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map([INDEX_BATCH as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let tx = self.store.conn_mut().transaction()?;
        // Pages that went to the trash leave the index.
        for table in ["page_fts", "page_tags", "page_index"] {
            tx.execute(
                &format!(
                    "DELETE FROM {table} WHERE page_id IN
                     (SELECT id FROM pages WHERE deleted_at IS NOT NULL)"
                ),
                [],
            )?;
        }
        tx.execute(
            "DELETE FROM page_links WHERE source_id IN
             (SELECT id FROM pages WHERE deleted_at IS NOT NULL)",
            [],
        )?;
        tx.execute(
            "DELETE FROM event_links WHERE page_id IN
             (SELECT id FROM pages WHERE deleted_at IS NOT NULL)",
            [],
        )?;
        let indexed = stale.len();
        for (id, title, updated_at) in stale {
            let page_id = parse_uuid(0, &id)?;
            let (base, updates) = read_doc_parts(&tx, page_id)?;
            let content = extract(&merge(base.as_deref(), &updates)?)?;
            tx.execute("DELETE FROM page_fts WHERE page_id = ?1", [&id])?;
            tx.execute(
                "INSERT INTO page_fts (page_id, title, body) VALUES (?1, ?2, ?3)",
                params![id, title, content.text],
            )?;
            tx.execute("DELETE FROM page_links WHERE source_id = ?1", [&id])?;
            for target in &content.links {
                tx.execute(
                    "INSERT OR IGNORE INTO page_links (source_id, target_id) VALUES (?1, ?2)",
                    params![id, target.to_string()],
                )?;
            }
            tx.execute("DELETE FROM event_links WHERE page_id = ?1", [&id])?;
            for event in &content.events {
                tx.execute(
                    "INSERT OR IGNORE INTO event_links (page_id, event_id) VALUES (?1, ?2)",
                    params![id, event.to_string()],
                )?;
            }
            tx.execute("DELETE FROM page_tags WHERE page_id = ?1", [&id])?;
            for tag in &content.tags {
                tx.execute(
                    "INSERT OR IGNORE INTO page_tags (page_id, tag) VALUES (?1, ?2)",
                    params![id, tag],
                )?;
            }
            tx.execute(
                "INSERT INTO page_index (page_id, indexed_at) VALUES (?1, ?2)
                 ON CONFLICT(page_id) DO UPDATE SET indexed_at = excluded.indexed_at",
                params![id, updated_at],
            )?;
        }
        tx.commit()?;
        Ok(indexed)
    }

    /// Pages whose title or content contains every word of `query`, best first.
    pub fn search(&mut self, query: &str) -> Result<Vec<SearchHit>> {
        let Some(fts) = fts_query(query) else {
            return Ok(Vec::new());
        };
        self.refresh_index()?;
        let columns = PAGE_COLUMNS
            .split(", ")
            .map(|c| format!("p.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {columns}, snippet(page_fts, 2, char(2), char(3), '…', 14)
             FROM page_fts JOIN pages p ON p.id = page_fts.page_id
             WHERE page_fts MATCH ?1 AND p.deleted_at IS NULL
             ORDER BY bm25(page_fts, 0.0, 8.0, 1.0) LIMIT {MAX_SEARCH_RESULTS}"
        ))?;
        let rows = stmt.query_map([fts], |r| {
            Ok(SearchHit {
                page: super::summary_from_row(r)?,
                // The snippet follows the page's own columns.
                snippet: r.get(PAGE_COLUMNS.split(", ").count())?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Live pages that link to `page_id`.
    pub fn backlinks(&mut self, page_id: Uuid) -> Result<Vec<PageSummary>> {
        self.refresh_index()?;
        let columns = PAGE_COLUMNS
            .split(", ")
            .map(|c| format!("p.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {columns} FROM page_links l JOIN pages p ON p.id = l.source_id
             WHERE l.target_id = ?1 AND p.deleted_at IS NULL ORDER BY p.id"
        ))?;
        let rows = stmt.query_map([page_id.to_string()], super::summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Live pages whose text links to the schedule event `event_id`.
    pub fn event_backlinks(&mut self, event_id: Uuid) -> Result<Vec<PageSummary>> {
        self.refresh_index()?;
        let columns = PAGE_COLUMNS
            .split(", ")
            .map(|c| format!("p.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {columns} FROM event_links l JOIN pages p ON p.id = l.page_id
             WHERE l.event_id = ?1 AND p.deleted_at IS NULL ORDER BY p.id"
        ))?;
        let rows = stmt.query_map([event_id.to_string()], super::summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every link between live pages and every tag, for the graph.
    pub fn page_graph(&mut self) -> Result<PageGraph> {
        self.refresh_index()?;
        let conn = self.store.conn();
        let mut links = conn.prepare(
            "SELECT l.source_id, l.target_id FROM page_links l
             JOIN pages s ON s.id = l.source_id AND s.deleted_at IS NULL
             JOIN pages t ON t.id = l.target_id AND t.deleted_at IS NULL
             WHERE l.source_id <> l.target_id",
        )?;
        let links = links
            .query_map([], |r| {
                let (a, b): (String, String) = (r.get(0)?, r.get(1)?);
                Ok((parse_uuid(0, &a)?, parse_uuid(1, &b)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut tags = conn.prepare("SELECT page_id, tag FROM page_tags ORDER BY tag, page_id")?;
        let tags = tags
            .query_map([], |r| {
                let id: String = r.get(0)?;
                Ok((parse_uuid(0, &id)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(PageGraph { links, tags })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::HashMap;
    use std::path::Path;
    use yrs::{XmlElementPrelim, XmlTextPrelim};

    fn workspace(dir: &Path) -> Workspace {
        let pass = SecretString::from("correct horse battery".to_owned());
        Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
    }

    /// A Yjs update shaped like the editor's: paragraphs of text, each
    /// optionally followed by a link to another page or an event.
    fn page_update(paragraphs: &[(&str, Option<Uuid>)]) -> Vec<u8> {
        page_update_with_events(paragraphs, &[])
    }

    /// The same, with `[[event]]` links carrying only the event's id.
    fn page_update_with_events(paragraphs: &[(&str, Option<Uuid>)], events: &[Uuid]) -> Vec<u8> {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
        let mut txn = doc.transact_mut();
        let mut events = events.iter();
        for (text, link) in paragraphs {
            let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
            paragraph.push_back(&mut txn, XmlTextPrelim::new(*text));
            if let Some(event) = events.next() {
                let attrs: HashMap<&str, String> = HashMap::from([
                    ("eventId", event.to_string()),
                    ("label", "EventTitle".to_owned()),
                ]);
                let element = paragraph.push_back(&mut txn, XmlElementPrelim::empty(PAGE_LINK));
                for (key, value) in attrs {
                    element.insert_attribute(&mut txn, key, value);
                }
                continue;
            }
            if let Some(target) = link {
                let attrs: HashMap<&str, String> = HashMap::from([
                    ("pageId", target.to_string()),
                    ("label", "LinkedTitle".to_owned()),
                ]);
                let element = paragraph.push_back(&mut txn, XmlElementPrelim::empty(PAGE_LINK));
                for (key, value) in attrs {
                    element.insert_attribute(&mut txn, key, value);
                }
            }
        }
        txn.encode_update_v1()
    }

    #[test]
    fn tags_are_found_only_at_the_start_of_a_word() {
        assert_eq!(
            tags_in(
                "#Chemistry and #ib-2026, not a#b or # alone or #1st, c#, ##x. Again #chemistry"
            ),
            ["chemistry", "ib-2026"]
        );
        assert!(tags_in("https://example.com/page#section").is_empty());
    }

    #[test]
    fn user_text_cannot_inject_search_syntax() {
        assert_eq!(
            fts_query("rate of reaction").unwrap(),
            "\"rate\" \"of\" \"reaction\"*"
        );
        assert_eq!(
            fts_query("title:x OR \"y\" NEAR(z)").unwrap(),
            "\"title\" \"x\" \"OR\" \"y\" \"NEAR\" \"z\"*"
        );
        assert!(fts_query("  *\"- ").is_none());
    }

    #[test]
    fn search_finds_content_and_titles_and_follows_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let chem = ws.create_page("Chemistry IA", None, None).unwrap();
        let tok = ws.create_page("TOK essay", None, None).unwrap();
        ws.append_update(
            chem.id,
            &page_update(&[("The colorimeter measures absorbance", None)]),
        )
        .unwrap();
        ws.append_update(tok.id, &page_update(&[("Knowledge and its tools", None)]))
            .unwrap();

        let hits = ws.search("colorim").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page.id, chem.id);
        assert!(
            hits[0].snippet.contains("\u{2}colorimeter\u{3}"),
            "{:?}",
            hits[0].snippet
        );

        // Titles match too, every word is required, and odd input is harmless.
        assert_eq!(ws.search("essay").unwrap()[0].page.id, tok.id);
        assert!(ws.search("colorimeter knowledge").unwrap().is_empty());
        assert!(ws.search("\"").unwrap().is_empty());
        assert!(ws.search("AND OR NOT (").is_ok());

        // An edit, a rename and the trash are all picked up.
        ws.append_update(tok.id, &page_update(&[("Paradigm shifts", None)]))
            .unwrap();
        assert_eq!(ws.search("paradigm").unwrap().len(), 1);
        ws.rename_page(chem.id, "Renamed investigation").unwrap();
        assert_eq!(ws.search("investigation").unwrap().len(), 1);
        ws.trash_page(chem.id).unwrap();
        assert!(ws.search("colorimeter").unwrap().is_empty());
        ws.restore_page(chem.id).unwrap();
        assert_eq!(ws.search("colorimeter").unwrap().len(), 1);
    }

    #[test]
    fn index_refreshes_in_batches_of_fifty() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        for n in 0..60 {
            let page = ws.create_page(&format!("Page {n}"), None, None).unwrap();
            ws.append_update(page.id, &page_update(&[("unique batch marker", None)]))
                .unwrap();
        }
        let indexed = |ws: &Workspace| -> i64 {
            ws.store()
                .conn()
                .query_row("SELECT COUNT(*) FROM page_index", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(indexed(&ws), 0);

        // One call indexes one batch, not the whole vault.
        assert_eq!(ws.refresh_index_batch().unwrap(), INDEX_BATCH);
        assert_eq!(indexed(&ws), INDEX_BATCH as i64);

        // The full refresh finishes the remaining batches, one at a time.
        ws.refresh_index().unwrap();
        assert_eq!(indexed(&ws), 60);
        assert_eq!(ws.refresh_index_batch().unwrap(), 0);
    }

    #[test]
    fn links_give_backlinks_and_graph_edges() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let a = ws.create_page("A", None, None).unwrap();
        let b = ws.create_page("B", None, None).unwrap();
        let gone = Uuid::now_v7();
        ws.append_update(
            a.id,
            &page_update(&[
                ("See #method in", Some(b.id)),
                ("and a dead link", Some(gone)),
            ]),
        )
        .unwrap();

        assert_eq!(
            ws.backlinks(b.id)
                .unwrap()
                .iter()
                .map(|p| p.id)
                .collect::<Vec<_>>(),
            [a.id]
        );
        assert!(ws.backlinks(a.id).unwrap().is_empty());
        let graph = ws.page_graph().unwrap();
        assert_eq!(
            graph.links,
            [(a.id, b.id)],
            "links to missing pages are left out"
        );
        assert_eq!(graph.tags, [(a.id, "method".to_owned())]);
        // The link's label is searchable text of the linking page.
        assert_eq!(ws.search("LinkedTitle").unwrap()[0].page.id, a.id);

        ws.trash_page(a.id).unwrap();
        assert!(ws.backlinks(b.id).unwrap().is_empty());
        assert_eq!(ws.page_graph().unwrap(), PageGraph::default());
    }

    #[test]
    fn event_links_fill_the_table_and_answer_backlinks() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let a = ws.create_page("A", None, None).unwrap();
        let event = Uuid::now_v7();
        ws.append_update(
            a.id,
            &page_update_with_events(&[("Before the ", None), ("revision", None)], &[event]),
        )
        .unwrap();

        let linked = |ws: &Workspace| -> Option<Uuid> {
            ws.store()
                .conn()
                .query_row(
                    "SELECT event_id FROM event_links WHERE page_id = ?1",
                    [a.id.to_string()],
                    |r| r.get::<_, String>(0),
                )
                .map(|id| parse_uuid(0, &id).unwrap())
                .ok()
        };
        ws.refresh_index().unwrap();
        assert_eq!(linked(&ws), Some(event));
        assert_eq!(
            ws.event_backlinks(event)
                .unwrap()
                .iter()
                .map(|p| p.id)
                .collect::<Vec<_>>(),
            [a.id]
        );
        assert!(ws.event_backlinks(Uuid::now_v7()).unwrap().is_empty());

        // The trash removes the page's rows.
        ws.trash_page(a.id).unwrap();
        ws.refresh_index().unwrap();
        assert_eq!(
            ws.store()
                .conn()
                .query_row("SELECT COUNT(*) FROM event_links", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
