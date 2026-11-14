//! The visibility rule: what a given app may see.
//!
//! Two checks apply to **every** result the door returns, and they live here
//! rather than in each handler so a new tool cannot forget them:
//!
//! 1. **Private** — a page marked private, or any page under a private page, is
//!    invisible to every app, whatever its scopes.
//! 2. **Scopes** — an app with tag filters only sees pages carrying one of its
//!    tags, and an app with subtree filters only sees pages inside one of those
//!    subtrees (or the subtree roots themselves). Collection entries are pages
//!    too, so they additionally require the `collections:read` scope: an app
//!    that may read Life must not read a list through `get_page` or `search`.
//!
//! A handler loads one [`Visibility`] per request and funnels every page it is
//! about to return through [`Visibility::can_read`] or
//! [`Visibility::filter_pages`]. That is what makes "Private is never served" a
//! property of the door rather than of each tool.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use uuid::Uuid;

use super::scopes::{AppScopes, COLLECTIONS_READ, DOCUMENTS_READ};
use crate::Result;

/// What the rule needs to know about one collection.
#[derive(Debug, Clone)]
struct CollectionFacts {
    name: String,
    private: bool,
}

/// What the rule needs to know about one document.
#[derive(Debug, Clone, Copy)]
struct DocumentFacts {
    private: bool,
    folder: Option<Uuid>,
}

/// The page facts that decide visibility for one app, loaded once per request.
#[derive(Debug, Clone)]
pub struct Visibility {
    scopes: AppScopes,
    /// Page id to its parent.
    parents: HashMap<Uuid, Option<Uuid>>,
    /// Page ids that are private themselves.
    private: HashSet<Uuid>,
    /// Page id to the tags on it, as the index stores them (lower-case).
    tags: HashMap<Uuid, Vec<String>>,
    /// Pages inside one of the app's allowed subtrees, roots included.
    in_subtree: HashSet<Uuid>,
    /// Whether the app's scopes restrict by subtrees.
    subtree_restricted: bool,
    /// Pages that are entries, and the collection each belongs to.
    page_collection: HashMap<Uuid, Uuid>,
    /// Every live collection, for its name and Private mark.
    collections: HashMap<Uuid, CollectionFacts>,
    /// Whether the app's scopes restrict it to some collections.
    collection_restricted: bool,
    /// Live documents and what decides their visibility.
    documents: HashMap<Uuid, DocumentFacts>,
    /// Folders the app's document allow-list opens, subfolders included.
    document_folders: HashSet<Uuid>,
    /// Whether a document-folder allow-list restricts this app.
    document_restricted: bool,
}

impl Visibility {
    /// Load the live page tree, private marks, tags and the app's subtrees once.
    pub fn load(conn: &Connection, scopes: AppScopes) -> Result<Self> {
        let mut parents = HashMap::new();
        let mut page_collection = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT id, parent_id, collection_id FROM pages WHERE deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, parent, collection) = row?;
                let Ok(id) = Uuid::parse_str(&id) else {
                    continue;
                };
                let parent = parent.and_then(|p| Uuid::parse_str(&p).ok());
                parents.insert(id, parent);
                if let Some(collection) = collection.and_then(|c| Uuid::parse_str(&c).ok()) {
                    page_collection.insert(id, collection);
                }
            }
        }
        let mut collections = HashMap::new();
        {
            let mut stmt =
                conn.prepare("SELECT id, name, private FROM collections WHERE deleted_at IS NULL")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (id, name, private) = row?;
                if let Ok(id) = Uuid::parse_str(&id) {
                    collections.insert(
                        id,
                        CollectionFacts {
                            name: name.to_lowercase(),
                            private: private != 0,
                        },
                    );
                }
            }
        }
        let mut private = HashSet::new();
        {
            let mut stmt = conn.prepare("SELECT id FROM pages WHERE private = 1")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            for row in rows {
                if let Ok(id) = Uuid::parse_str(&row?) {
                    private.insert(id);
                }
            }
        }
        let mut tags: HashMap<Uuid, Vec<String>> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT page_id, tag FROM page_tags")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, tag) = row?;
                if let Ok(id) = Uuid::parse_str(&id) {
                    tags.entry(id).or_default().push(tag);
                }
            }
        }
        let mut documents = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT id, folder_id, private FROM documents
                 WHERE deleted_at IS NULL AND purged_at IS NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (id, folder, private) = row?;
                let Ok(id) = Uuid::parse_str(&id) else {
                    continue;
                };
                documents.insert(
                    id,
                    DocumentFacts {
                        private: private != 0,
                        folder: folder.and_then(|folder| Uuid::parse_str(&folder).ok()),
                    },
                );
            }
        }
        let folders: Vec<(Uuid, String, Option<Uuid>)> = {
            let mut stmt = conn.prepare(
                "SELECT id, name, parent_id FROM document_folders WHERE deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            let mut folders = Vec::new();
            for row in rows {
                let (id, name, parent) = row?;
                let Ok(id) = Uuid::parse_str(&id) else {
                    continue;
                };
                folders.push((
                    id,
                    name.to_lowercase(),
                    parent.and_then(|parent| Uuid::parse_str(&parent).ok()),
                ));
            }
            folders
        };
        let document_restricted = scopes.document_restricted();
        let mut document_folders = HashSet::new();
        if document_restricted {
            let roots: HashSet<Uuid> = folders
                .iter()
                .filter(|(id, name, _)| {
                    scopes.document_folders.contains(&id.to_string())
                        || scopes.document_folders.contains(name)
                })
                .map(|(id, _, _)| *id)
                .collect();
            document_folders = roots.clone();
            for (id, _, _) in &folders {
                let mut at = Some(*id);
                let mut depth = 0;
                while let Some(folder) = at {
                    let parent = folders
                        .iter()
                        .find(|(candidate, _, _)| *candidate == folder)
                        .and_then(|(_, _, parent)| *parent);
                    if let Some(parent) = parent {
                        if roots.contains(&parent) {
                            document_folders.insert(*id);
                            break;
                        }
                        at = Some(parent);
                    } else {
                        at = None;
                    }
                    depth += 1;
                    if depth > folders.len() + 1 {
                        break;
                    }
                }
            }
        }
        let subtree_restricted = scopes.subtree_restricted();
        let collection_restricted = scopes.collection_restricted();
        let mut visibility = Self {
            scopes,
            parents,
            private,
            tags,
            in_subtree: HashSet::new(),
            subtree_restricted,
            page_collection,
            collections,
            collection_restricted,
            documents,
            document_folders,
            document_restricted,
        };
        if subtree_restricted {
            let roots: Vec<Uuid> = visibility.scopes.subtrees.iter().copied().collect();
            visibility.in_subtree = visibility.pages_under(&roots);
        }
        Ok(visibility)
    }

    /// Every live page that is one of `roots` or inside one of them.
    fn pages_under(&self, roots: &[Uuid]) -> HashSet<Uuid> {
        let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (id, parent) in &self.parents {
            if let Some(parent) = parent {
                children.entry(*parent).or_default().push(*id);
            }
        }
        let mut inside = HashSet::new();
        let mut stack: Vec<Uuid> = roots.to_vec();
        while let Some(id) = stack.pop() {
            if !self.parents.contains_key(&id) || !inside.insert(id) {
                continue;
            }
            if let Some(kids) = children.get(&id) {
                stack.extend(kids.iter().copied());
            }
        }
        inside
    }

    /// Whether `page_id` is private, itself or through an ancestor.
    pub fn is_private(&self, page_id: Uuid) -> bool {
        let mut at = Some(page_id);
        let mut seen = 0usize;
        while let Some(id) = at {
            if self.private.contains(&id) {
                return true;
            }
            // A cycle cannot be built through the app, but guard against one
            // stored by hand so a broken tree cannot hang a request.
            seen += 1;
            if seen > self.parents.len() + 1 {
                return true;
            }
            at = self.parents.get(&id).copied().flatten();
        }
        false
    }

    pub fn tags_of(&self, page_id: Uuid) -> &[String] {
        self.tags.get(&page_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether the page is live (not in the trash, not purged). The `parents`
    /// map is built from the live pages only, so membership decides it.
    pub fn is_live(&self, page_id: Uuid) -> bool {
        self.parents.contains_key(&page_id)
    }

    /// The collection that governs a page: its own, or an ancestor's when the
    /// page sits inside an entry. A child of an entry inherits the collection's
    /// Private mark and its allow-list, just as it inherits a Private page.
    pub fn collection_of_page(&self, page_id: Uuid) -> Option<Uuid> {
        let mut at = Some(page_id);
        let mut seen = 0usize;
        while let Some(id) = at {
            if let Some(collection) = self.page_collection.get(&id) {
                return Some(*collection);
            }
            seen += 1;
            if seen > self.parents.len() + 1 {
                return None;
            }
            at = self.parents.get(&id).copied().flatten();
        }
        None
    }

    /// Whether the app may read a document at all. It needs the documents
    /// scope, the document must be live and not Private, and a folder
    /// allow-list (when set) must open the folder it sits in.
    pub fn can_read_document(&self, document_id: Uuid) -> bool {
        if !self.scopes.allows(DOCUMENTS_READ) {
            return false;
        }
        let Some(facts) = self.documents.get(&document_id) else {
            return false;
        };
        if facts.private {
            return false;
        }
        if self.document_restricted {
            return facts
                .folder
                .is_some_and(|folder| self.document_folders.contains(&folder));
        }
        true
    }

    pub fn is_document_private(&self, document_id: Uuid) -> bool {
        self.documents
            .get(&document_id)
            .is_some_and(|facts| facts.private)
    }

    /// Every live document the app may read, for tools that walk them.
    pub fn visible_document_ids(&self) -> Vec<Uuid> {
        self.documents
            .keys()
            .copied()
            .filter(|id| self.can_read_document(*id))
            .collect()
    }

    /// Whether the app may read a collection at all. A Private collection is
    /// invisible to every app, whatever its scopes; an allow-list narrows the
    /// rest by id or name.
    pub fn can_read_collection(&self, collection_id: Uuid) -> bool {
        let Some(facts) = self.collections.get(&collection_id) else {
            return false;
        };
        if facts.private {
            return false;
        }
        if self.collection_restricted {
            let id = collection_id.to_string();
            return self.scopes.collections.contains(&id)
                || self.scopes.collections.contains(&facts.name);
        }
        true
    }

    /// Whether the app may see this page at all. A page that is not live (a
    /// trashed page, or an id that never existed) is never readable.
    pub fn can_read(&self, page_id: Uuid) -> bool {
        if !self.is_live(page_id) {
            return false;
        }
        if self.is_private(page_id) {
            return false;
        }
        if let Some(collection) = self.collection_of_page(page_id) {
            // An entry is a page, but it belongs to a collection. Reading Life
            // alone must never open a list: the collections scope is required
            // as well as the Private and allow-list checks below.
            if !self.scopes.allows(COLLECTIONS_READ) {
                return false;
            }
            if !self.can_read_collection(collection) {
                return false;
            }
        }
        if self.subtree_restricted && !self.in_subtree.contains(&page_id) {
            return false;
        }
        if self.scopes.tag_restricted()
            && !self
                .tags_of(page_id)
                .iter()
                .any(|tag| self.scopes.tags.contains(tag))
        {
            return false;
        }
        true
    }

    /// Keep only the pages the app may see, preserving order.
    pub fn filter_pages<T>(
        &self,
        items: impl IntoIterator<Item = T>,
        page_of: impl Fn(&T) -> Uuid,
    ) -> Vec<T> {
        items
            .into_iter()
            .filter(|item| self.can_read(page_of(item)))
            .collect()
    }

    /// Every live page the app may read, for tools that walk the whole tree.
    pub fn visible_page_ids(&self) -> Vec<Uuid> {
        self.parents
            .keys()
            .copied()
            .filter(|id| self.can_read(*id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Workspace;
    use crate::door::scopes::AppScopes;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn visibility(ws: &Workspace, scopes: AppScopes) -> Visibility {
        Visibility::load(ws.store().conn(), scopes).unwrap()
    }

    #[test]
    fn private_pages_and_their_children_are_invisible() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let journal = ws.create_page("Journal", None, None).unwrap();
        let entry = ws.create_page("Entry", None, Some(journal.id)).unwrap();
        let public = ws.create_page("Public", None, None).unwrap();
        ws.set_page_private(journal.id, true).unwrap();

        let vis = visibility(&ws, AppScopes::life_read());
        assert!(!vis.can_read(journal.id));
        assert!(!vis.can_read(entry.id), "children inherit the private mark");
        assert!(vis.can_read(public.id));

        // Clearing the mark on the parent opens the subtree again.
        ws.set_page_private(journal.id, false).unwrap();
        let vis = visibility(&ws, AppScopes::life_read());
        assert!(vis.can_read(entry.id));
    }

    #[test]
    fn a_subtree_scope_hides_everything_outside_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let chem = ws.create_page("Chem", None, Some(school.id)).unwrap();
        let other = ws.create_page("Other", None, None).unwrap();

        let vis = visibility(
            &ws,
            AppScopes {
                subtrees: BTreeSet::from([school.id]),
                ..Default::default()
            },
        );
        assert!(vis.can_read(school.id));
        assert!(
            vis.can_read(chem.id),
            "pages inside the subtree are visible"
        );
        assert!(!vis.can_read(other.id));
    }

    #[test]
    fn a_tag_scope_only_opens_tagged_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let tagged = ws.create_page("Tagged", None, None).unwrap();
        let plain = ws.create_page("Plain", None, None).unwrap();
        ws.store()
            .conn()
            .execute(
                "INSERT INTO page_tags (page_id, tag) VALUES (?1, 'chem')",
                [tagged.id.to_string()],
            )
            .unwrap();

        let vis = visibility(
            &ws,
            AppScopes {
                tags: BTreeSet::from(["chem".to_owned()]),
                ..Default::default()
            },
        );
        assert!(vis.can_read(tagged.id));
        assert!(!vis.can_read(plain.id));
    }

    #[test]
    fn trashed_and_unknown_pages_are_never_readable() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let live = ws.create_page("Live", None, None).unwrap();
        let trashed = ws.create_page("Trashed", None, None).unwrap();
        ws.trash_page(trashed.id).unwrap();

        let vis = visibility(&ws, AppScopes::life_read());
        assert!(vis.is_live(live.id));
        assert!(vis.can_read(live.id));

        // A trashed page is not live, so no tool can read it.
        assert!(!vis.is_live(trashed.id));
        assert!(!vis.can_read(trashed.id));

        // An id that never existed is refused the same way.
        let unknown = Uuid::now_v7();
        assert!(!vis.is_live(unknown));
        assert!(!vis.can_read(unknown));
    }

    #[test]
    fn a_private_collection_hides_its_entries_and_their_children() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let diary = ws.create_collection("Diary", None, None, true).unwrap();
        let entry = ws.create_entry(diary.id, "A quiet day").unwrap();
        let child = ws.create_page("Morning", None, Some(entry.id)).unwrap();
        let public = ws.create_collection("Books", None, None, false).unwrap();
        let book = ws.create_entry(public.id, "Dune").unwrap();

        let entries_scope = AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            ..Default::default()
        };
        let vis = visibility(&ws, entries_scope);
        assert!(!vis.can_read_collection(diary.id));
        assert!(!vis.can_read(entry.id));
        assert!(
            !vis.can_read(child.id),
            "a child of an entry is private too"
        );
        assert!(vis.can_read_collection(public.id));
        assert!(vis.can_read(book.id));
    }

    #[test]
    fn a_collection_allow_list_limits_which_entries_are_readable() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let films = ws.create_collection("Films", None, None, false).unwrap();
        let book = ws.create_entry(books.id, "Dune").unwrap();
        let film = ws.create_entry(films.id, "Arrival").unwrap();
        let ordinary = ws.create_page("Notes", None, None).unwrap();

        // An allow-list may name the collection by id or by name.
        let entries_scope = |collections: BTreeSet<String>| AppScopes {
            sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
            collections,
            ..Default::default()
        };
        let by_name = visibility(&ws, entries_scope(BTreeSet::from(["books".to_owned()])));
        assert!(by_name.can_read(book.id));
        assert!(!by_name.can_read(film.id));

        let by_id = visibility(&ws, entries_scope(BTreeSet::from([films.id.to_string()])));
        assert!(by_id.can_read(film.id));
        assert!(!by_id.can_read(book.id));
        // An ordinary page is not an entry, so the allow-list leaves it alone.
        assert!(by_id.can_read(ordinary.id));
    }

    #[test]
    fn entries_need_the_collections_scope_even_when_the_collection_is_public() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let books = ws.create_collection("Books", None, None, false).unwrap();
        let entry = ws.create_entry(books.id, "Dune").unwrap();

        // Life alone never opens a list, whatever the collection's privacy.
        let life_only = visibility(&ws, AppScopes::life_read());
        assert!(!life_only.can_read(entry.id));
        assert!(life_only.can_read_collection(books.id));

        // The collections scope opens it, and its allow-list still applies.
        let collections = visibility(
            &ws,
            AppScopes {
                sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
                ..Default::default()
            },
        );
        assert!(collections.can_read(entry.id));
        let elsewhere = visibility(
            &ws,
            AppScopes {
                sections: BTreeSet::from([COLLECTIONS_READ.to_owned()]),
                collections: BTreeSet::from(["films".to_owned()]),
                ..Default::default()
            },
        );
        assert!(!elsewhere.can_read(entry.id));
    }

    #[test]
    fn filter_pages_preserves_order_and_drops_the_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let a = ws.create_page("A", None, None).unwrap();
        let b = ws.create_page("B", None, None).unwrap();
        let c = ws.create_page("C", None, None).unwrap();
        ws.set_page_private(b.id, true).unwrap();

        let vis = visibility(&ws, AppScopes::life_read());
        let kept = vis.filter_pages(vec![a.id, b.id, c.id], |id| *id);
        assert_eq!(kept, vec![a.id, c.id]);
    }
}
