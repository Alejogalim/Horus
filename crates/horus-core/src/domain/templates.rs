//! Page templates, stored in the vault.
//!
//! A template is a snapshot of one page and its subpages: title, icon, order
//! and full Yjs body. "New page from template" copies the snapshot into new
//! pages, so editing one never changes the template. The three built-ins that
//! ship with Horus are Markdown strings in this module; saving a page as a
//! template stores the live tree in `page_templates`/`page_template_pages`.
//!
//! Nothing here is a file on disk: templates are encrypted and synced like the
//! pages they came from.

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{clean_title, markdown, Workspace};
use crate::{Error, Result};

/// The three templates that need no setup.
pub const BUILTIN_TEMPLATES: &[(&str, &str, &str)] = &[
    (
        "builtin:meeting-notes",
        "Meeting notes",
        "# Attendees\n\n- \n\n# Agenda\n\n1. \n\n# Notes\n\n\n\n# Decisions\n\n\n\n# Next steps\n\n- [ ] \n",
    ),
    (
        "builtin:ib-lesson-notes",
        "IB lesson notes",
        "# Topic\n\n## Syllabus link\n\n\n\n## Key ideas\n\n- \n\n## Examples\n\n\n\n## Questions to ask\n\n- \n\n## Homework\n\n- [ ] \n",
    ),
    (
        "builtin:weekly-review",
        "Weekly review",
        "# What went well\n\n\n\n# What was hard\n\n\n\n# Next week\n\n- [ ] \n\n# Notes\n\n",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TemplateSummary {
    /// `builtin:<name>` for the three built in, a UUID for saved ones.
    pub id: String,
    pub name: String,
    pub builtin: bool,
    /// How many pages one copy makes.
    pub pages: u64,
}

/// One page of a saved template, as it is copied into a new page tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePage {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub icon: Option<String>,
    pub position: String,
    /// Full Yjs state.
    pub state: Vec<u8>,
}

struct SavedTemplate {
    id: Uuid,
}

impl Workspace {
    /// Built-in templates first, then saved ones by name.
    pub fn list_templates(&self) -> Result<Vec<TemplateSummary>> {
        let mut templates: Vec<TemplateSummary> = BUILTIN_TEMPLATES
            .iter()
            .map(|(id, name, _)| TemplateSummary {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                builtin: true,
                pages: 1,
            })
            .collect();
        let mut stmt = self.store().conn().prepare(
            "SELECT t.id, t.name, (SELECT COUNT(*) FROM page_template_pages p
                                 WHERE p.template_id = t.id)
             FROM page_templates t
             WHERE t.deleted_at IS NULL
             ORDER BY t.name, t.id",
        )?;
        let saved = stmt.query_map([], |r| {
            Ok(TemplateSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                builtin: false,
                pages: r.get::<_, i64>(2)? as u64,
            })
        })?;
        templates.extend(saved.collect::<rusqlite::Result<Vec<_>>>()?);
        Ok(templates)
    }

    /// Save a page and its subpages as a template.
    pub fn save_page_as_template(&mut self, page_id: Uuid, name: &str) -> Result<TemplateSummary> {
        let name = clean_title(name)?;
        if name.is_empty() {
            return Err(Error::InvalidInput("a template needs a name".into()));
        }
        let pages = self.template_snapshot(page_id)?;
        let template_id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO page_templates (id, name, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![template_id.to_string(), name, now, hlc, device],
        )?;
        for page in &pages {
            tx.execute(
                "INSERT INTO page_template_pages
                 (template_id, id, parent_id, title, icon, position, state)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    template_id.to_string(),
                    page.id.to_string(),
                    page.parent_id.map(|id| id.to_string()),
                    page.title,
                    page.icon,
                    page.position,
                    page.state
                ],
            )?;
        }
        tx.commit()?;
        Ok(TemplateSummary {
            id: template_id.to_string(),
            name: name.to_owned(),
            builtin: false,
            pages: pages.len() as u64,
        })
    }

    /// Create a new page, and a template's subpages under it, inside
    /// `parent_id` (or at the top level).
    ///
    /// Either every page is made or none is: a failure along the way removes
    /// the pages already written, so a broken template never leaves a
    /// half-built copy in the vault.
    pub fn create_page_from_template(
        &mut self,
        template_id: &str,
        parent_id: Option<Uuid>,
    ) -> Result<super::PageSummary> {
        let mut created: Vec<Uuid> = Vec::new();
        let result = self.instantiate_template(template_id, parent_id, &mut created);
        if result.is_err() {
            // The pages are brand new and unreferenced; removing the rows
            // entirely is cleaner than a tombstone for something never shown.
            let _ = self.delete_created_pages(&created);
        }
        result
    }

    fn instantiate_template(
        &mut self,
        template_id: &str,
        parent_id: Option<Uuid>,
        created: &mut Vec<Uuid>,
    ) -> Result<super::PageSummary> {
        if let Some((_, name, body)) = BUILTIN_TEMPLATES
            .iter()
            .find(|(id, _, _)| *id == template_id)
        {
            let page = self.create_page(name, None, parent_id)?;
            created.push(page.id);
            let state = markdown::markdown_to_page(body, &|_| None)?;
            self.append_update(page.id, &state)?;
            return Ok(page);
        }
        let saved = self
            .saved_template(template_id)?
            .ok_or_else(|| Error::InvalidInput("that template no longer exists".into()))?;
        let mut pages = self.saved_template_pages(saved.id)?;
        if pages.is_empty() {
            return Err(Error::InvalidInput("that template has no pages".into()));
        }
        // Parents before children: the snapshot is a tree, so each pass takes
        // the rows whose parent (if any) already has a new id.
        let mut made: Vec<super::PageSummary> = Vec::new();
        let mut mapping: std::collections::HashMap<Uuid, Uuid> = Default::default();
        let parent_of = parent_id;
        while !pages.is_empty() {
            let mut rest = Vec::new();
            let mut progress = false;
            for page in pages {
                let new_parent = match page.parent_id {
                    None => parent_of,
                    Some(old) => match mapping.get(&old) {
                        Some(new) => Some(*new),
                        None => {
                            rest.push(page);
                            continue;
                        }
                    },
                };
                let mut new_page = self.create_page(&page.title, None, new_parent)?;
                created.push(new_page.id);
                if let Some(icon) = &page.icon {
                    self.set_page_icon(new_page.id, Some(icon))?;
                    new_page.icon = Some(icon.clone());
                }
                self.append_update(new_page.id, &page.state)?;
                mapping.insert(page.id, new_page.id);
                made.push(new_page);
                progress = true;
            }
            if !progress {
                return Err(Error::InvalidInput(
                    "that template's pages do not form a tree".into(),
                ));
            }
            pages = rest;
        }
        made.into_iter()
            .next()
            .ok_or_else(|| Error::InvalidInput("that template has no pages".into()))
    }

    /// Remove pages a failed instantiation had already written. Children go
    /// first so no foreign key is left pointing at a missing row.
    fn delete_created_pages(&mut self, ids: &[Uuid]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let tx = self.store.conn_mut().transaction()?;
        for id in ids.iter().rev() {
            let id = id.to_string();
            tx.execute("DELETE FROM page_updates WHERE page_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM page_docs WHERE page_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM page_links WHERE source_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM page_tags WHERE page_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM page_index WHERE page_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM page_fts WHERE page_id = ?1", [id.as_str()])?;
            tx.execute("DELETE FROM pages WHERE id = ?1", [id.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove a saved template. Built-ins cannot be removed.
    pub fn delete_template(&mut self, template_id: &str) -> Result<()> {
        let id = Uuid::parse_str(template_id)
            .map_err(|_| Error::InvalidInput("built-in templates cannot be deleted".into()))?;
        let (_, hlc) = self.clock.tick();
        let changed = self.store().conn().execute(
            "UPDATE page_templates SET deleted_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                super::now_ms(),
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("that template no longer exists".into()));
        }
        Ok(())
    }

    fn saved_template(&self, template_id: &str) -> Result<Option<SavedTemplate>> {
        let Ok(id) = Uuid::parse_str(template_id) else {
            return Ok(None);
        };
        let conn = self.store().conn();
        let found = conn
            .query_row(
                "SELECT t.id FROM page_templates t
                 WHERE t.id = ?1 AND t.deleted_at IS NULL",
                [id.to_string()],
                |r| {
                    Ok(SavedTemplate {
                        id: super::parse_uuid(0, &r.get::<_, String>(0)?)?,
                    })
                },
            )
            .optional()?;
        Ok(found)
    }

    fn saved_template_pages(&self, template_id: Uuid) -> Result<Vec<TemplatePage>> {
        let mut stmt = self.store().conn().prepare(
            "SELECT id, parent_id, title, icon, position, state
             FROM page_template_pages WHERE template_id = ?1
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map([template_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let parent: Option<String> = r.get(1)?;
            Ok(TemplatePage {
                id: super::parse_uuid(0, &id)?,
                parent_id: parent
                    .as_deref()
                    .map(|value| super::parse_uuid(1, value))
                    .transpose()?,
                title: r.get(2)?,
                icon: r.get(3)?,
                position: r.get(4)?,
                state: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The page and its live subpages as snapshot rows, parents first.
    fn template_snapshot(&self, page_id: Uuid) -> Result<Vec<TemplatePage>> {
        let ids: Vec<String> = {
            let mut stmt = self.store().conn().prepare(
                "WITH RECURSIVE tree(id) AS (
                     SELECT id FROM pages WHERE id = ?1 AND deleted_at IS NULL
                     UNION ALL
                     SELECT p.id FROM pages p JOIN tree ON p.parent_id = tree.id
                     WHERE p.deleted_at IS NULL)
                 SELECT id FROM tree",
            )?;
            let rows = stmt
                .query_map([page_id.to_string()], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            rows
        };
        if ids.is_empty() {
            return Err(Error::PageNotFound(page_id));
        }
        let mut pages: Vec<TemplatePage> = Vec::new();
        for id in ids {
            let snapshot_id = super::parse_uuid(0, &id).map_err(Error::Database)?;
            let loaded = self.load_page(snapshot_id)?;
            // The snapshot is a tree of its own. The root's real parent is
            // outside it, so it becomes the template's first page; keeping it
            // would make instantiation wait for a page that is not there.
            let parent_id = if snapshot_id == page_id {
                None
            } else {
                loaded.page.parent_id
            };
            pages.push(TemplatePage {
                id: loaded.page.id,
                parent_id,
                title: loaded.page.title,
                icon: loaded.page.icon,
                position: loaded.page.position,
                state: loaded.state,
            });
        }
        // A stable order so a snapshot sorts the same way on every save.
        pages.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
        Ok(pages)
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

    fn text_of(state: &[u8]) -> String {
        markdown::page_plain_text(state, &markdown::MarkdownOptions::default()).unwrap()
    }

    #[test]
    fn builtins_are_listed_and_create_a_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let list = ws.list_templates().unwrap();
        assert_eq!(list.len(), BUILTIN_TEMPLATES.len());
        assert!(list.iter().all(|template| template.builtin));
        assert_eq!(list[0].name, "Meeting notes");

        let page = ws
            .create_page_from_template("builtin:meeting-notes", None)
            .unwrap();
        assert_eq!(page.title, "Meeting notes");
        let markdown = ws.page_markdown(page.id, &|_| None).unwrap();
        assert!(markdown.contains("# Attendees"), "{markdown}");
        assert!(markdown.contains("Next steps"), "{markdown}");
        assert!(matches!(
            ws.create_page_from_template("builtin:nope", None),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn a_saved_page_tree_is_copied() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let parent = ws.create_page("Lesson", None, None).unwrap();
        let child = ws.create_page("Handout", None, Some(parent.id)).unwrap();
        ws.append_update(parent.id, &update("parent body")).unwrap();
        ws.append_update(child.id, &update("child body")).unwrap();
        ws.set_page_icon(child.id, Some("\u{1F4C4}")).unwrap();

        let template = ws.save_page_as_template(parent.id, "My lesson").unwrap();
        assert_eq!(template.pages, 2);
        assert!(!template.builtin);

        let copy = ws.create_page_from_template(&template.id, None).unwrap();
        assert_eq!(copy.title, "Lesson");
        let pages = ws.list_pages().unwrap();
        let copied_child = pages
            .iter()
            .find(|page| page.parent_id == Some(copy.id))
            .expect("the child is copied too");
        assert_eq!(copied_child.title, "Handout");
        assert_eq!(copied_child.icon.as_deref(), Some("\u{1F4C4}"));
        assert_eq!(
            text_of(&ws.load_page(copy.id).unwrap().state),
            text_of(&update("parent body"))
        );
        assert_eq!(
            text_of(&ws.load_page(copied_child.id).unwrap().state),
            text_of(&update("child body"))
        );
        // Copies are independent pages.
        assert_ne!(copied_child.id, child.id);
    }

    #[test]
    fn a_nested_page_is_saved_with_its_own_subtree_and_instantiated_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let outside = ws.create_page("Outside", None, None).unwrap();
        let child = ws.create_page("Child", None, Some(outside.id)).unwrap();
        let grandchild = ws.create_page("Grand", None, Some(child.id)).unwrap();
        ws.append_update(grandchild.id, &update("deep body"))
            .unwrap();

        // The root's real parent is outside the snapshot; the copy must start
        // inside the parent chosen at instantiation, not wait for `outside`.
        let template = ws.save_page_as_template(child.id, "Subtree").unwrap();
        assert_eq!(template.pages, 2);
        let elsewhere = ws.create_page("Elsewhere", None, None).unwrap();
        let copy = ws
            .create_page_from_template(&template.id, Some(elsewhere.id))
            .unwrap();
        assert_eq!(copy.title, "Child");
        assert_eq!(copy.parent_id, Some(elsewhere.id));

        let pages = ws.list_pages().unwrap();
        let copied_grand = pages
            .iter()
            .find(|page| page.parent_id == Some(copy.id) && page.title == "Grand")
            .expect("the grandchild is copied");
        assert_eq!(
            text_of(&ws.load_page(copied_grand.id).unwrap().state),
            "deep body"
        );
        // The original tree is untouched.
        assert_eq!(
            pages
                .iter()
                .find(|page| page.id == grandchild.id)
                .and_then(|page| page.parent_id),
            Some(child.id)
        );
    }

    #[test]
    fn a_broken_template_leaves_no_stray_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let parent = ws.create_page("Parent", None, None).unwrap();
        let source = ws.create_page("Source", None, None).unwrap();
        let template = ws.save_page_as_template(source.id, "Broken").unwrap();
        // A row whose parent is missing from the snapshot cannot be placed.
        ws.store()
            .conn()
            .execute(
                "INSERT INTO page_template_pages
                 (template_id, id, parent_id, title, icon, position, state)
                 VALUES (?1, ?2, ?3, 'Orphan', NULL, 'VZ', ?4)",
                params![
                    template.id,
                    Uuid::now_v7().to_string(),
                    Uuid::now_v7().to_string(),
                    Vec::<u8>::new()
                ],
            )
            .unwrap();

        let before = ws.list_pages().unwrap().len();
        let error = ws
            .create_page_from_template(&template.id, Some(parent.id))
            .unwrap_err();
        assert!(matches!(error, Error::InvalidInput(_)), "{error:?}");
        let after = ws.list_pages().unwrap();
        assert_eq!(after.len(), before, "no half-built copy stays behind");
        assert!(after.iter().all(|page| page.title != "Orphan"));
    }

    #[test]
    fn a_saved_template_can_be_deleted_but_a_builtin_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let page = ws.create_page("List", None, None).unwrap();
        let template = ws.save_page_as_template(page.id, "Shopping").unwrap();
        ws.delete_template(&template.id).unwrap();
        assert_eq!(ws.list_templates().unwrap().len(), BUILTIN_TEMPLATES.len());
        assert!(matches!(
            ws.delete_template("builtin:weekly-review"),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.save_page_as_template(page.id, "   "),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.save_page_as_template(Uuid::now_v7(), "x"),
            Err(Error::PageNotFound(_))
        ));
    }
}
