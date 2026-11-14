//! The Tags view: every `#tag` in the vault, with the pages that carry it.
//!
//! Tags are derived from page text by [`super::index`], so this module reads
//! the same tables the search index does and only has to bring it up to date
//! first. It never writes anything of its own.

use serde::Serialize;

use super::{PageSummary, Workspace, PAGE_COLUMNS};
use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagSummary {
    pub tag: String,
    /// How many live pages mention the tag.
    pub pages: u64,
}

impl Workspace {
    /// Every tag with its page count, alphabetically.
    pub fn list_tags(&mut self) -> Result<Vec<TagSummary>> {
        self.refresh_index()?;
        let mut stmt = self.store().conn().prepare(
            "SELECT t.tag, COUNT(*) FROM page_tags t
             JOIN pages p ON p.id = t.page_id
             WHERE p.deleted_at IS NULL
             GROUP BY t.tag
             ORDER BY t.tag",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagSummary {
                tag: r.get(0)?,
                pages: r.get::<_, i64>(1)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Live pages that carry `tag`, in sidebar order.
    pub fn pages_with_tag(&mut self, tag: &str) -> Result<Vec<PageSummary>> {
        self.refresh_index()?;
        let columns = PAGE_COLUMNS
            .split(", ")
            .map(|column| format!("p.{column}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.store().conn().prepare(&format!(
            "SELECT {columns} FROM page_tags t JOIN pages p ON p.id = t.page_id
             WHERE t.tag = ?1 AND p.deleted_at IS NULL
             ORDER BY p.pinned DESC, p.position, p.id"
        ))?;
        let rows = stmt.query_map([tag], super::summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;
    use yrs::{Doc, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};

    fn workspace(dir: &Path) -> Workspace {
        let pass = SecretString::from("correct horse battery".to_owned());
        Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
    }

    fn update(text: &str) -> Vec<u8> {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        let mut txn = doc.transact_mut();
        let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
        paragraph.push_back(&mut txn, XmlTextPrelim::new(text.to_owned()));
        txn.encode_update_v1()
    }

    #[test]
    fn tags_are_listed_with_their_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let a = ws.create_page("A", None, None).unwrap();
        let b = ws.create_page("B", None, None).unwrap();
        ws.append_update(a.id, &update("#Chem and #ib-2026"))
            .unwrap();
        ws.append_update(b.id, &update("More #chem and #school"))
            .unwrap();

        let tags = ws.list_tags().unwrap();
        assert_eq!(
            tags,
            [
                TagSummary {
                    tag: "chem".to_owned(),
                    pages: 2
                },
                TagSummary {
                    tag: "ib-2026".to_owned(),
                    pages: 1
                },
                TagSummary {
                    tag: "school".to_owned(),
                    pages: 1
                },
            ]
        );
        let chem = ws.pages_with_tag("chem").unwrap();
        assert_eq!(
            chem.iter().map(|page| page.id).collect::<Vec<_>>(),
            [a.id, b.id]
        );
        assert!(ws.pages_with_tag("nope").unwrap().is_empty());

        // The trash and an edit are reflected.
        ws.trash_page(a.id).unwrap();
        assert_eq!(
            ws.pages_with_tag("chem")
                .unwrap()
                .iter()
                .map(|page| page.id)
                .collect::<Vec<_>>(),
            [b.id]
        );
        ws.trash_page(b.id).unwrap();
        assert!(ws.pages_with_tag("chem").unwrap().is_empty());
        assert!(ws.list_tags().unwrap().is_empty());
    }

    #[test]
    fn tag_pages_come_in_sidebar_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let first = ws.create_page("First", None, None).unwrap();
        let second = ws.create_page("Second", None, None).unwrap();
        let third = ws.create_page("Third", None, None).unwrap();
        for page in [&first, &second, &third] {
            ws.append_update(page.id, &update("#topic")).unwrap();
        }
        ws.move_page_ordered(third.id, None, Some(first.id))
            .unwrap();
        let pages = ws.pages_with_tag("topic").unwrap();
        let titles: Vec<&str> = pages.iter().map(|page| page.title.as_str()).collect();
        assert_eq!(titles, ["Third", "First", "Second"]);
    }
}
