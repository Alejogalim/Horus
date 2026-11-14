//! Pages, their Yjs documents, and projects.
//!
//! Page bodies are Yjs documents stored as a compacted state (`page_docs`)
//! plus appended updates (`page_updates`). This module is the only place that
//! interprets them, using `yrs`.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use secrecy::SecretString;
use serde::Serialize;
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

use crate::store::Store;
use crate::vault::{self, KdfParams, RecoveryKey, UnlockedVault};
use crate::{Error, Result};

mod backup;
mod git;
mod index;
mod markdown;
#[cfg(test)]
mod markdown_test;
mod preview;
mod projects;
pub mod semantic;
mod summary;
mod transfer;
pub use backup::{list_backups, restore_backup, BackupInfo, BACKUPS_KEPT, BACKUP_INTERVAL_MS};
pub use git::{git_info, ChangedFile, Commit, GitInfo};
pub use index::{PageGraph, SearchHit, INDEX_BATCH, MAX_SEARCH_RESULTS};
pub use markdown::{
    markdown_to_page, page_markdown, page_markdown_doc, page_plain_text, page_to_markdown,
    MarkdownOptions, FRAGMENT as MARKDOWN_FRAGMENT, HIDDEN_PAGE_TEXT,
};
pub use preview::{
    image_mime, read_image, read_text, TextPreview, MAX_IMAGE_BYTES, MAX_TEXT_BYTES,
};
pub use projects::{FileEntry, ProjectSummary, MAX_DIR_ENTRIES};
pub use summary::{
    folder_modified_ms, folder_summary, FileInfo, FolderSummary, LanguageInfo, ReadmeExcerpt,
    MAX_WALK_ENTRIES,
};
pub use transfer::{
    checked_root, ExportSummary, ImportSummary, ASSETS_DIR, INDEX_FILE, MAX_IMPORT_PAGES,
};

/// Pending updates are folded into `page_docs` once a page reaches this many.
pub const COMPACT_AFTER_UPDATES: i64 = 200;
/// Largest single Yjs update accepted from the webview.
pub const MAX_UPDATE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;
/// Trashed pages are removed for good after this long.
pub const TRASH_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

const PAGE_COLUMNS: &str =
    "id, title, created_at, updated_at, pinned, project_id, deleted_at, parent_id, private";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageSummary {
    pub id: Uuid,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub pinned: bool,
    pub project_id: Option<Uuid>,
    /// Set while the page is in the trash.
    pub deleted_at: Option<i64>,
    /// The page this one sits inside, if any.
    pub parent_id: Option<Uuid>,
    /// Whether this page itself carries the Private mark. Its subpages inherit
    /// it, which is worked out from the tree rather than stored per row.
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageState {
    pub page: PageSummary,
    /// Full Yjs state (v1 update encoding), compacted state merged with
    /// pending updates. Empty document if the page was never edited.
    pub state: Vec<u8>,
}

/// Hybrid logical clock: wall-clock milliseconds plus a counter, so values
/// issued by one device are strictly increasing. Encoded as a sortable string.
struct Hlc {
    device_id: Uuid,
    last_ms: i64,
    counter: u16,
}

impl Hlc {
    fn new(device_id: Uuid) -> Self {
        Hlc {
            device_id,
            last_ms: 0,
            counter: 0,
        }
    }

    /// Continue after `stored` (an hlc string written earlier), so a wall
    /// clock that moved backwards cannot issue a smaller value.
    fn seed(&mut self, stored: &str) {
        let mut parts = stored.split('-');
        let ms = parts.next().and_then(|p| p.parse::<i64>().ok());
        let counter = parts.next().and_then(|p| u16::from_str_radix(p, 16).ok());
        if let (Some(ms), Some(counter)) = (ms, counter) {
            if (ms, counter) > (self.last_ms, self.counter) {
                self.last_ms = ms;
                self.counter = counter;
            }
        }
    }

    fn tick(&mut self) -> (i64, String) {
        let now = now_ms();
        if now > self.last_ms {
            self.last_ms = now;
            self.counter = 0;
        } else {
            self.counter = self.counter.saturating_add(1);
        }
        let hlc = format!(
            "{:013}-{:04x}-{}",
            self.last_ms,
            self.counter,
            self.device_id.simple()
        );
        (self.last_ms, hlc)
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The model folder sits beside the vault database, inside the data folder.
fn model_dir_for(database_path: &Path) -> PathBuf {
    database_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("models")
}

/// Ids of a live page and every live page inside it, including the page.
fn live_subtree_ids(conn: &Connection, page_id: Uuid) -> Result<Vec<Uuid>> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE tree(id) AS (
             SELECT ?1 UNION ALL
             SELECT p.id FROM pages p JOIN tree ON p.parent_id = tree.id
             WHERE p.deleted_at IS NULL)
         SELECT id FROM tree",
    )?;
    let rows = stmt.query_map([page_id.to_string()], |r| r.get::<_, String>(0))?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect())
}

fn uuid_of(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| Error::Document("a stored page id is corrupt".into()))
}

/// An unlocked vault's data layer. Dropping it closes the database.
pub struct Workspace {
    store: Store,
    device_id: Uuid,
    clock: Hlc,
    /// Set by creation until the caller takes it to show the user.
    recovery_key: Option<RecoveryKey>,
    /// Where the local embedding model lives, beside the vault.
    model_dir: PathBuf,
    /// The loaded embedder, once the owner set it up (or a test fake).
    embedder: Option<Box<dyn semantic::Embedder>>,
}

impl Workspace {
    /// The recovery key of a vault that was just created. Returns it once.
    pub fn take_recovery_key(&mut self) -> Option<RecoveryKey> {
        self.recovery_key.take()
    }

    /// Create a new vault in `dir` (header plus database, see
    /// [`vault::create_with_params`]) and return it unlocked.
    pub fn create(dir: &Path, passphrase: &SecretString) -> Result<Self> {
        Self::create_with_params(dir, passphrase, KdfParams::DEFAULT)
    }

    pub fn create_with_params(
        dir: &Path,
        passphrase: &SecretString,
        params: KdfParams,
    ) -> Result<Self> {
        let (mut unlocked, store) = vault::create_with_params(dir, passphrase, params, |u| {
            Store::open(&u.database_path, &u.database_key)
        })?;
        let model_dir = model_dir_for(&unlocked.database_path);
        let mut workspace = Self::from_store(store, unlocked.device_id, model_dir)?;
        workspace.recovery_key = unlocked.recovery_key.take();
        Ok(workspace)
    }

    /// Open the database of an unlocked vault. A missing database is an
    /// error: opening would silently create an empty one under the old header.
    pub fn open(vault: UnlockedVault) -> Result<Self> {
        if !vault.database_path.is_file() {
            return Err(Error::DatabaseUnreadable);
        }
        let model_dir = model_dir_for(&vault.database_path);
        let store = Store::open(&vault.database_path, &vault.database_key)?;
        Self::from_store(store, vault.device_id, model_dir)
    }

    fn from_store(store: Store, device_id: Uuid, model_dir: PathBuf) -> Result<Self> {
        let mut clock = Hlc::new(device_id);
        let newest: Option<String> = store.conn().query_row(
            "SELECT MAX(h) FROM (
                 SELECT MAX(hlc) AS h FROM pages
                 UNION ALL SELECT MAX(hlc) FROM page_docs
                 UNION ALL SELECT MAX(hlc) FROM page_updates
                 UNION ALL SELECT MAX(hlc) FROM projects)",
            [],
            |r| r.get(0),
        )?;
        if let Some(newest) = newest {
            clock.seed(&newest);
        }
        let mut workspace = Workspace {
            store,
            device_id,
            clock,
            recovery_key: None,
            model_dir,
            embedder: None,
        };
        workspace.purge_expired_trash(now_ms())?;
        Ok(workspace)
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Create a page, optionally as a note of a project and optionally inside
    /// another page.
    pub fn create_page(
        &mut self,
        title: &str,
        project_id: Option<Uuid>,
        parent_id: Option<Uuid>,
    ) -> Result<PageSummary> {
        let title = clean_title(title)?;
        if let Some(project_id) = project_id {
            projects::ensure_project(self.store.conn(), project_id)?;
        }
        if let Some(parent_id) = parent_id {
            ensure_page(self.store.conn(), parent_id)?;
        }
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO pages (id, title, project_id, parent_id, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7)",
            params![
                id.to_string(),
                title,
                project_id.map(|p| p.to_string()),
                parent_id.map(|p| p.to_string()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        semantic::record_change(&tx, id, semantic::ChangeKind::Created, now)?;
        tx.commit()?;
        Ok(PageSummary {
            id,
            title: title.to_owned(),
            created_at: now,
            updated_at: now,
            pinned: false,
            project_id,
            deleted_at: None,
            parent_id,
            private: false,
        })
    }

    /// Put a page inside another page, or at the top level (`None`). A page
    /// cannot be moved inside itself or one of its own subpages.
    pub fn move_page(&mut self, page_id: Uuid, new_parent: Option<Uuid>) -> Result<()> {
        if let Some(parent) = new_parent {
            ensure_page(self.store.conn(), parent)?;
            let inside_itself: bool = self.store.conn().query_row(
                "WITH RECURSIVE up(id) AS (
                     SELECT ?1 UNION SELECT p.parent_id FROM pages p JOIN up ON p.id = up.id
                     WHERE p.parent_id IS NOT NULL)
                 SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)",
                params![parent.to_string(), page_id.to_string()],
                |r| r.get(0),
            )?;
            if inside_itself {
                return Err(Error::InvalidInput(
                    "a page cannot be moved inside itself".into(),
                ));
            }
        }
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE pages SET parent_id = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                page_id.to_string(),
                new_parent.map(|p| p.to_string()),
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::PageNotFound(page_id));
        }
        semantic::record_change(&tx, page_id, semantic::ChangeKind::Updated, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Mark a page, or clear the mark, as Private. Private pages and their
    /// subpages are invisible to every paired app (see [`crate::door`]).
    pub fn set_page_private(&mut self, page_id: Uuid, private: bool) -> Result<()> {
        // The mark is inherited, so a subpage becomes (or stops being) hidden
        // with its ancestor. Record it for the subtree: an app that could read
        // a subpage must be told it is gone, and one that could not is not
        // told anything about text.
        let subtree = live_subtree_ids(self.store.conn(), page_id)?;
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE pages SET private = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                page_id.to_string(),
                private as i64,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::PageNotFound(page_id));
        }
        let kind = if private {
            semantic::ChangeKind::Private
        } else {
            semantic::ChangeKind::Updated
        };
        for id in subtree {
            semantic::record_change(&tx, id, kind, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether the mark sits on this page itself. A page under a private page
    /// is private through its parent, which the door works out per request.
    pub fn is_page_private(&self, page_id: Uuid) -> Result<bool> {
        Ok(self.store.conn().query_row(
            "SELECT private FROM pages WHERE id = ?1 AND deleted_at IS NULL",
            [page_id.to_string()],
            |r| r.get::<_, i64>(0),
        )? != 0)
    }

    /// Ids of the pages that carry a Private mark, for the sidebar.
    pub fn private_page_ids(&self) -> Result<Vec<Uuid>> {
        let mut stmt = self
            .store
            .conn()
            .prepare("SELECT id FROM pages WHERE private = 1 AND deleted_at IS NULL")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .collect())
    }

    /// Live pages: pinned first, then oldest first (UUIDv7 order is creation order).
    pub fn list_pages(&self) -> Result<Vec<PageSummary>> {
        self.query_pages("deleted_at IS NULL ORDER BY pinned DESC, id")
    }

    /// Pages in the trash, most recently deleted first.
    pub fn list_trash(&self) -> Result<Vec<PageSummary>> {
        self.query_pages("deleted_at IS NOT NULL AND purged_at IS NULL ORDER BY deleted_at DESC")
    }

    fn query_pages(&self, filter: &str) -> Result<Vec<PageSummary>> {
        let mut stmt = self
            .store
            .conn()
            .prepare(&format!("SELECT {PAGE_COLUMNS} FROM pages WHERE {filter}"))?;
        let rows = stmt.query_map([], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_page(&mut self, page_id: Uuid, title: &str) -> Result<()> {
        let title = clean_title(title)?;
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE pages SET title = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                page_id.to_string(),
                title,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::PageNotFound(page_id));
        }
        semantic::record_change(&tx, page_id, semantic::ChangeKind::Updated, now)?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_page_pinned(&mut self, page_id: Uuid, pinned: bool) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE pages SET pinned = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![page_id.to_string(), pinned, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::PageNotFound(page_id));
        }
        semantic::record_change(&tx, page_id, semantic::ChangeKind::Updated, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Move a page and its subpages to the trash. They can be restored for
    /// [`TRASH_RETENTION_MS`].
    pub fn trash_page(&mut self, page_id: Uuid) -> Result<()> {
        ensure_page(self.store.conn(), page_id)?;
        let subtree = live_subtree_ids(self.store.conn(), page_id)?;
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "WITH RECURSIVE tree(id) AS (
                 SELECT ?1 UNION ALL
                 SELECT p.id FROM pages p JOIN tree ON p.parent_id = tree.id
                 WHERE p.deleted_at IS NULL)
             UPDATE pages SET deleted_at = ?2, pinned = 0, hlc = ?3, device_id = ?4
             WHERE id IN (SELECT id FROM tree) AND deleted_at IS NULL",
            params![page_id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        for id in subtree {
            semantic::record_change(&tx, id, semantic::ChangeKind::Trashed, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Ids of a trashed page plus the subpages that went to the trash with it
    /// (same moment). Subpages trashed separately earlier are not included.
    fn trashed_together(&self, page_id: Uuid) -> Result<Vec<String>> {
        let mut stmt = self.store.conn().prepare(
            // Pages trashed by one call share its hlc, which is unique per
            // call; two calls in the same millisecond share `deleted_at`.
            // A trashed page's hlc only changes when it leaves the trash.
            "WITH RECURSIVE tree(id, op) AS (
                 SELECT id, hlc FROM pages
                 WHERE id = ?1 AND deleted_at IS NOT NULL AND purged_at IS NULL
                 UNION ALL
                 SELECT p.id, tree.op FROM pages p JOIN tree ON p.parent_id = tree.id
                 WHERE p.deleted_at IS NOT NULL AND p.hlc = tree.op AND p.purged_at IS NULL)
             SELECT id FROM tree",
        )?;
        let ids = stmt
            .query_map([page_id.to_string()], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        if ids.is_empty() {
            return Err(Error::PageNotFound(page_id));
        }
        Ok(ids)
    }

    /// Bring a page back from the trash, with the subpages trashed along with
    /// it. If the page it used to sit inside is still in the trash, it comes
    /// back at the top level.
    pub fn restore_page(&mut self, page_id: Uuid) -> Result<()> {
        let ids = self.trashed_together(page_id)?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        for id in &ids {
            tx.execute(
                "UPDATE pages SET deleted_at = NULL, updated_at = ?2, hlc = ?3, device_id = ?4
                 WHERE id = ?1",
                params![id, now, hlc, device],
            )?;
        }
        tx.execute(
            "UPDATE pages SET parent_id = NULL WHERE id = ?1 AND parent_id IN
             (SELECT id FROM pages WHERE deleted_at IS NOT NULL)",
            [page_id.to_string()],
        )?;
        for id in &ids {
            semantic::record_change(&tx, uuid_of(id)?, semantic::ChangeKind::Updated, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove the content of a trashed page, and of the subpages trashed with
    /// it, for good. Only empty tombstone rows stay, so the deletion can sync.
    pub fn purge_page(&mut self, page_id: Uuid) -> Result<()> {
        let ids = self.trashed_together(page_id)?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        for id in &ids {
            tx.execute(
                "UPDATE pages SET purged_at = ?2, title = '', icon = NULL, hlc = ?3, device_id = ?4
                 WHERE id = ?1",
                params![id, now, hlc, device],
            )?;
            tx.execute("DELETE FROM page_updates WHERE page_id = ?1", [id])?;
            tx.execute("DELETE FROM page_docs WHERE page_id = ?1", [id])?;
            semantic::record_change(&tx, uuid_of(id)?, semantic::ChangeKind::Deleted, now)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Purge every page that has been in the trash longer than the retention.
    fn purge_expired_trash(&mut self, now: i64) -> Result<()> {
        let expired: Vec<String> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT id FROM pages
                 WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND deleted_at < ?1",
            )?;
            let rows = stmt.query_map([now - TRASH_RETENTION_MS], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in expired {
            if let Ok(id) = Uuid::parse_str(&id) {
                // A subpage may already be gone with its parent.
                match self.purge_page(id) {
                    Ok(()) | Err(Error::PageNotFound(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    /// Append one Yjs update. Compacts when the page reaches
    /// [`COMPACT_AFTER_UPDATES`] pending updates.
    pub fn append_update(&mut self, page_id: Uuid, update: &[u8]) -> Result<()> {
        if update.is_empty() || update.len() > MAX_UPDATE_BYTES {
            return Err(Error::InvalidInput("update size out of range".into()));
        }
        Update::decode_v1(update)
            .map_err(|_| Error::InvalidInput("not a valid Yjs update".into()))?;

        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        ensure_page(&tx, page_id)?;
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM page_updates WHERE page_id = ?1",
            [page_id.to_string()],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO page_updates (id, page_id, seq, update_data, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::now_v7().to_string(),
                page_id.to_string(),
                seq,
                update,
                hlc,
                device
            ],
        )?;
        tx.execute(
            "UPDATE pages SET updated_at = ?2, hlc = ?3, device_id = ?4 WHERE id = ?1",
            params![page_id.to_string(), now, hlc, device],
        )?;
        semantic::record_change(&tx, page_id, semantic::ChangeKind::Updated, now)?;
        let pending: i64 = tx.query_row(
            "SELECT count(*) FROM page_updates WHERE page_id = ?1",
            [page_id.to_string()],
            |r| r.get(0),
        )?;
        if pending >= COMPACT_AFTER_UPDATES {
            compact_in(&tx, page_id, &hlc, &device)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Fold pending updates into the compacted state now.
    pub fn compact_page(&mut self, page_id: Uuid) -> Result<()> {
        let (_, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        ensure_page(&tx, page_id)?;
        compact_in(&tx, page_id, &hlc, &device)?;
        tx.commit()?;
        Ok(())
    }

    /// Load a page: compacted state merged with pending updates.
    pub fn load_page(&self, page_id: Uuid) -> Result<PageState> {
        let conn = self.store.conn();
        let page = conn
            .query_row(
                &format!("SELECT {PAGE_COLUMNS} FROM pages WHERE id = ?1 AND deleted_at IS NULL"),
                [page_id.to_string()],
                summary_from_row,
            )
            .optional()?
            .ok_or(Error::PageNotFound(page_id))?;
        let (base, updates) = read_doc_parts(conn, page_id)?;
        Ok(PageState {
            page,
            state: merge(base.as_deref(), &updates)?,
        })
    }

    /// A page and its body as Markdown, the way `lib/markdown.ts` writes it.
    /// The title lookup is how `[[links]]` find their current names.
    pub fn page_markdown(
        &self,
        page_id: Uuid,
        titles: &dyn Fn(Uuid) -> Option<String>,
    ) -> Result<String> {
        let loaded = self.load_page(page_id)?;
        markdown::page_markdown(
            &loaded.page.title,
            &loaded.state,
            &markdown::MarkdownOptions::titles(titles),
        )
    }

    /// A page as Markdown for a reader who may see only some pages. A link to a
    /// page `visible` refuses renders as a neutral placeholder instead of its
    /// stored label, which would disclose that page's title.
    pub fn page_markdown_visible(
        &self,
        page_id: Uuid,
        titles: &dyn Fn(Uuid) -> Option<String>,
        visible: &dyn Fn(Uuid) -> bool,
    ) -> Result<String> {
        let loaded = self.load_page(page_id)?;
        markdown::page_markdown(
            &loaded.page.title,
            &loaded.state,
            &markdown::MarkdownOptions {
                titles: Some(titles),
                link_visible: Some(visible),
                ..markdown::MarkdownOptions::default()
            },
        )
    }

    /// A page's words with no Markdown around them.
    pub fn page_plain_text(&self, page_id: Uuid) -> Result<String> {
        let loaded = self.load_page(page_id)?;
        markdown::page_plain_text(&loaded.state, &markdown::MarkdownOptions::default())
    }

    /// A page's words for a reader who may see only some pages. A link to a
    /// page `visible` refuses contributes no title.
    pub fn page_plain_text_visible(
        &self,
        page_id: Uuid,
        visible: &dyn Fn(Uuid) -> bool,
    ) -> Result<String> {
        let loaded = self.load_page(page_id)?;
        markdown::page_plain_text(
            &loaded.state,
            &markdown::MarkdownOptions {
                link_visible: Some(visible),
                ..markdown::MarkdownOptions::default()
            },
        )
    }
}

fn clean_title(title: &str) -> Result<&str> {
    let title = title.trim();
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::InvalidInput(format!(
            "title is longer than {MAX_TITLE_CHARS} characters"
        )));
    }
    Ok(title)
}

fn parse_uuid(column: usize, text: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// Reads a row selected with [`PAGE_COLUMNS`].
fn summary_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PageSummary> {
    let id: String = r.get(0)?;
    let project_id: Option<String> = r.get(5)?;
    Ok(PageSummary {
        id: parse_uuid(0, &id)?,
        title: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
        pinned: r.get(4)?,
        project_id: project_id
            .as_deref()
            .map(|p| parse_uuid(5, p))
            .transpose()?,
        deleted_at: r.get(6)?,
        parent_id: r
            .get::<_, Option<String>>(7)?
            .as_deref()
            .map(|p| parse_uuid(7, p))
            .transpose()?,
        private: r.get::<_, i64>(8)? != 0,
    })
}

fn ensure_page(conn: &Connection, page_id: Uuid) -> Result<()> {
    let found: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pages WHERE id = ?1 AND deleted_at IS NULL)",
        [page_id.to_string()],
        |r| r.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::PageNotFound(page_id))
    }
}

type DocParts = (Option<Vec<u8>>, Vec<Vec<u8>>);

fn read_doc_parts(conn: &Connection, page_id: Uuid) -> Result<DocParts> {
    let base: Option<Vec<u8>> = conn
        .query_row(
            "SELECT state FROM page_docs WHERE page_id = ?1 AND deleted_at IS NULL",
            [page_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let mut stmt = conn.prepare(
        "SELECT update_data FROM page_updates
         WHERE page_id = ?1 AND deleted_at IS NULL ORDER BY seq",
    )?;
    let updates = stmt
        .query_map([page_id.to_string()], |r| r.get::<_, Vec<u8>>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((base, updates))
}

/// Merge a compacted state and updates into one full-state update.
fn merge(base: Option<&[u8]>, updates: &[Vec<u8>]) -> Result<Vec<u8>> {
    let doc = Doc::new();
    {
        let mut txn = doc.transact_mut();
        for bytes in base.into_iter().chain(updates.iter().map(Vec::as_slice)) {
            let update = Update::decode_v1(bytes)
                .map_err(|e| Error::Document(format!("stored update is corrupt: {e}")))?;
            txn.apply_update(update)
                .map_err(|e| Error::Document(format!("cannot apply update: {e}")))?;
        }
    }
    let txn = doc.transact();
    Ok(txn.encode_state_as_update_v1(&StateVector::default()))
}

fn compact_in(conn: &Connection, page_id: Uuid, hlc: &str, device: &str) -> Result<()> {
    let (base, updates) = read_doc_parts(conn, page_id)?;
    if updates.is_empty() {
        return Ok(());
    }
    let state = merge(base.as_deref(), &updates)?;
    conn.execute(
        "INSERT INTO page_docs (id, page_id, state, hlc, device_id)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(page_id) DO UPDATE
         SET state = excluded.state, hlc = excluded.hlc, device_id = excluded.device_id",
        params![
            Uuid::now_v7().to_string(),
            page_id.to_string(),
            state,
            hlc,
            device
        ],
    )?;
    // Hard delete: compacted updates carry no tombstone value.
    conn.execute(
        "DELETE FROM page_updates WHERE page_id = ?1",
        [page_id.to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use yrs::{GetString, Text};

    const PASS: &str = "correct horse battery";

    fn open(dir: &Path) -> Workspace {
        let pass = SecretString::from(PASS.to_owned());
        if vault::exists(dir) {
            Workspace::open(vault::unlock(dir, &pass).unwrap()).unwrap()
        } else {
            Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
        }
    }

    /// An update that inserts `text` into the Yjs text named "t".
    fn insert_update(doc: &Doc, at: u32, text: &str) -> Vec<u8> {
        let t = doc.get_or_insert_text("t");
        let mut txn = doc.transact_mut();
        t.insert(&mut txn, at, text);
        txn.encode_update_v1()
    }

    fn read_text(state: &[u8]) -> String {
        let doc = Doc::new();
        let t = doc.get_or_insert_text("t");
        doc.transact_mut()
            .apply_update(Update::decode_v1(state).unwrap())
            .unwrap();
        let txn = doc.transact();
        t.get_string(&txn)
    }

    #[test]
    fn append_and_load_round_trip_including_compaction() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();

        // An empty page loads as an empty document.
        assert_eq!(read_text(&ws.load_page(page.id).unwrap().state), "");

        let client = Doc::new();
        ws.append_update(page.id, &insert_update(&client, 0, "hello"))
            .unwrap();
        ws.append_update(page.id, &insert_update(&client, 5, " world"))
            .unwrap();
        assert_eq!(
            read_text(&ws.load_page(page.id).unwrap().state),
            "hello world"
        );

        // Explicit compaction empties the update log and keeps the content.
        ws.compact_page(page.id).unwrap();
        let pending: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM page_updates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pending, 0);
        assert_eq!(
            read_text(&ws.load_page(page.id).unwrap().state),
            "hello world"
        );

        // Updates after compaction merge with the compacted state.
        ws.append_update(page.id, &insert_update(&client, 11, "!"))
            .unwrap();
        assert_eq!(
            read_text(&ws.load_page(page.id).unwrap().state),
            "hello world!"
        );

        // Reopening the vault (lock then unlock) reads the same content.
        drop(ws);
        let ws = open(dir.path());
        assert_eq!(ws.list_pages().unwrap().len(), 1);
        assert_eq!(
            read_text(&ws.load_page(page.id).unwrap().state),
            "hello world!"
        );
    }

    #[test]
    fn auto_compacts_at_threshold() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Many", None, None).unwrap();
        let client = Doc::new();
        let mut expected = String::new();
        for i in 0..COMPACT_AFTER_UPDATES + 5 {
            let ch = char::from(b'a' + (i % 26) as u8).to_string();
            ws.append_update(page.id, &insert_update(&client, i as u32, &ch))
                .unwrap();
            expected.push_str(&ch);
        }
        let docs: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM page_docs", [], |r| r.get(0))
            .unwrap();
        let pending: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM page_updates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(docs, 1);
        assert_eq!(pending, 5);
        assert_eq!(read_text(&ws.load_page(page.id).unwrap().state), expected);
    }

    #[test]
    fn clock_resumes_after_the_newest_stored_hlc() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("a", None, None).unwrap();
        // Pretend a previous session ran with a wall clock far in the future.
        let future = format!("9999999999999-0007-{}", ws.device_id.simple());
        ws.store()
            .conn()
            .execute(
                "UPDATE pages SET hlc = ?2 WHERE id = ?1",
                params![page.id.to_string(), future],
            )
            .unwrap();
        drop(ws);

        let mut ws = open(dir.path());
        let next = ws.create_page("b", None, None).unwrap();
        let hlc: String = ws
            .store()
            .conn()
            .query_row(
                "SELECT hlc FROM pages WHERE id = ?1",
                [next.id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert!(hlc > future, "{hlc} should sort after {future}");
        assert!(hlc.starts_with("9999999999999-0008-"), "{hlc}");
    }

    #[test]
    fn missing_database_is_not_silently_recreated() {
        let dir = tempfile::tempdir().unwrap();
        drop(open(dir.path()));
        std::fs::remove_file(vault::database_path(dir.path())).unwrap();
        let unlocked = vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap();
        assert!(matches!(
            Workspace::open(unlocked),
            Err(Error::DatabaseUnreadable)
        ));
        assert!(!vault::database_path(dir.path()).exists());
    }

    #[test]
    fn rejects_bad_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("x", None, None).unwrap();
        assert!(matches!(
            ws.append_update(page.id, &[]),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.append_update(page.id, &[0xff, 0xff, 0xff, 0xff, 0xff]),
            Err(Error::InvalidInput(_))
        ));
        let good = insert_update(&Doc::new(), 0, "a");
        assert!(matches!(
            ws.append_update(Uuid::now_v7(), &good),
            Err(Error::PageNotFound(_))
        ));
        assert!(matches!(
            ws.load_page(Uuid::now_v7()),
            Err(Error::PageNotFound(_))
        ));
        assert!(matches!(
            ws.create_page(&"t".repeat(MAX_TITLE_CHARS + 1), None, None),
            Err(Error::InvalidInput(_))
        ));
    }

    /// Every file under `dir` (database, WAL, shm, header) is scanned.
    fn dir_contains(dir: &Path, needle: &[u8]) -> bool {
        std::fs::read_dir(dir).unwrap().any(|e| {
            let bytes = std::fs::read(e.unwrap().path()).unwrap();
            bytes.windows(needle.len()).any(|w| w == needle)
        })
    }

    #[test]
    fn vault_files_contain_no_known_plaintext() {
        const TITLE: &str = "PlaintextTitleMarker-7f3a";
        const BODY: &str = "PlaintextBodyMarker-91bc";
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page(TITLE, None, None).unwrap();
        ws.append_update(page.id, &insert_update(&Doc::new(), 0, BODY))
            .unwrap();
        // Force the second storage path too: compacted state in page_docs.
        let page2 = ws.create_page("second", None, None).unwrap();
        ws.append_update(page2.id, &insert_update(&Doc::new(), 0, BODY))
            .unwrap();
        ws.compact_page(page2.id).unwrap();

        // Scan while the connection is open (data may still sit in the
        // WAL) and again after it closes (checkpointed into the main file).
        assert!(!dir_contains(dir.path(), TITLE.as_bytes()));
        assert!(!dir_contains(dir.path(), BODY.as_bytes()));
        drop(ws);
        assert!(!dir_contains(dir.path(), TITLE.as_bytes()));
        assert!(!dir_contains(dir.path(), BODY.as_bytes()));
        // The data is really there, though.
        let ws = open(dir.path());
        assert_eq!(ws.list_pages().unwrap()[0].title, TITLE);

        // Positive control: the scanner does find plaintext in an unkeyed
        // SQLite file, so a pass above is meaningful.
        let plain = tempfile::tempdir().unwrap();
        let conn = Connection::open(plain.path().join("plain.db")).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE t (v TEXT); INSERT INTO t VALUES ('{TITLE}');"
        ))
        .unwrap();
        drop(conn);
        assert!(dir_contains(plain.path(), TITLE.as_bytes()));
    }

    #[test]
    fn rename_pin_trash_restore_and_purge() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let first = ws.create_page("First", None, None).unwrap();
        let second = ws.create_page("Second", None, None).unwrap();
        ws.append_update(second.id, &insert_update(&Doc::new(), 0, "body"))
            .unwrap();

        ws.rename_page(first.id, "  Renamed  ").unwrap();
        ws.set_page_pinned(second.id, true).unwrap();
        let titles: Vec<String> = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .map(|p| p.title)
            .collect();
        assert_eq!(titles, ["Second", "Renamed"], "pinned pages come first");

        ws.trash_page(second.id).unwrap();
        assert_eq!(ws.list_pages().unwrap().len(), 1);
        assert_eq!(ws.list_trash().unwrap()[0].id, second.id);
        // A trashed page cannot be opened, edited or renamed.
        assert!(matches!(
            ws.load_page(second.id),
            Err(Error::PageNotFound(_))
        ));
        assert!(matches!(
            ws.rename_page(second.id, "x"),
            Err(Error::PageNotFound(_))
        ));

        ws.restore_page(second.id).unwrap();
        assert_eq!(read_text(&ws.load_page(second.id).unwrap().state), "body");
        assert!(ws.list_trash().unwrap().is_empty());

        // Purging needs the page to be in the trash first.
        assert!(matches!(
            ws.purge_page(second.id),
            Err(Error::PageNotFound(_))
        ));
        ws.trash_page(second.id).unwrap();
        ws.purge_page(second.id).unwrap();
        assert!(ws.list_trash().unwrap().is_empty());
        assert!(matches!(
            ws.restore_page(second.id),
            Err(Error::PageNotFound(_))
        ));
        let content_rows: i64 = ws
            .store()
            .conn()
            .query_row(
                "SELECT (SELECT count(*) FROM page_updates) + (SELECT count(*) FROM page_docs)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(content_rows, 0);
    }

    #[test]
    fn old_trash_is_purged_when_the_vault_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let old = ws.create_page("Old", None, None).unwrap();
        let recent = ws.create_page("Recent", None, None).unwrap();
        ws.trash_page(old.id).unwrap();
        ws.trash_page(recent.id).unwrap();
        ws.store()
            .conn()
            .execute(
                "UPDATE pages SET deleted_at = deleted_at - ?2 WHERE id = ?1",
                params![old.id.to_string(), TRASH_RETENTION_MS + 1000],
            )
            .unwrap();
        drop(ws);

        let ws = open(dir.path());
        let trash = ws.list_trash().unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, recent.id);
    }

    #[test]
    fn pages_nest_and_the_trash_follows_the_tree() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let school = ws.create_page("School", None, None).unwrap();
        let chem = ws.create_page("Chemistry", None, Some(school.id)).unwrap();
        let lab = ws.create_page("Lab 1", None, Some(chem.id)).unwrap();
        let other = ws.create_page("Other", None, None).unwrap();
        assert_eq!(lab.parent_id, Some(chem.id));

        // No cycles: not inside itself, not inside its own subpage.
        for target in [school.id, chem.id, lab.id] {
            assert!(matches!(
                ws.move_page(school.id, Some(target)),
                Err(Error::InvalidInput(_))
            ));
        }
        assert!(matches!(
            ws.move_page(lab.id, Some(Uuid::now_v7())),
            Err(Error::PageNotFound(_))
        ));
        ws.move_page(lab.id, Some(other.id)).unwrap();
        ws.move_page(lab.id, Some(chem.id)).unwrap();

        // Lab 1 goes to the trash on its own first, then the whole tree.
        ws.trash_page(lab.id).unwrap();
        ws.store()
            .conn()
            .execute(
                "UPDATE pages SET deleted_at = deleted_at - 5000 WHERE id = ?1",
                [lab.id.to_string()],
            )
            .unwrap();
        ws.trash_page(school.id).unwrap();
        assert_eq!(ws.list_pages().unwrap().len(), 1);
        assert_eq!(ws.list_trash().unwrap().len(), 3);

        // Restoring the tree brings back what went with it, not Lab 1.
        ws.restore_page(school.id).unwrap();
        let live: Vec<String> = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .map(|p| p.title)
            .collect();
        assert_eq!(live, ["School", "Chemistry", "Other"]);

        // A subpage restored while its parent is still trashed comes back at the top.
        ws.trash_page(chem.id).unwrap();
        ws.restore_page(lab.id).unwrap();
        let lab_now = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|p| p.id == lab.id)
            .unwrap();
        assert_eq!(lab_now.parent_id, None);

        // Purging a tree removes its subpages' content too.
        ws.move_page(lab.id, Some(school.id)).unwrap();
        ws.trash_page(school.id).unwrap();
        ws.purge_page(school.id).unwrap();
        assert_eq!(
            ws.list_trash()
                .unwrap()
                .iter()
                .map(|p| p.id)
                .collect::<Vec<_>>(),
            [chem.id]
        );
    }

    #[test]
    fn pages_trashed_separately_in_the_same_millisecond_stay_separate() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let parent = ws.create_page("Parent", None, None).unwrap();
        let child = ws.create_page("Child", None, Some(parent.id)).unwrap();
        ws.trash_page(child.id).unwrap();
        ws.trash_page(parent.id).unwrap();
        // Force the worst case: both trash calls in the same millisecond.
        ws.store()
            .conn()
            .execute(
                "UPDATE pages SET deleted_at = (SELECT deleted_at FROM pages WHERE id = ?1)",
                [parent.id.to_string()],
            )
            .unwrap();
        ws.purge_page(parent.id).unwrap();
        let left: Vec<Uuid> = ws.list_trash().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(
            left,
            [child.id],
            "the child was trashed on its own and must survive"
        );
        ws.restore_page(child.id).unwrap();
        assert_eq!(ws.list_pages().unwrap()[0].parent_id, None);
    }
}
