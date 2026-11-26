//! Documents: the owner's files, stored encrypted, previewed, exported and
//! edited outside Horus.
//!
//! The file store is editor-agnostic on purpose: [`Workspace::import_document`]
//! writes bytes, [`Workspace::add_version`] writes a new version, and
//! [`Workspace::document_versions`] lists them. "Editing mode" is a handler
//! declaration (see [`handlers`]), so a future Horus editor can edit the store
//! directly without changing anything below this module.
//!
//! Metadata lives in the encrypted vault. The bytes live in `files/` beside it,
//! one encrypted blob per version (see [`filestore`]), and are included in
//! backups.

mod extract;
mod filestore;
mod handlers;
mod html;
mod preview;
mod session;

pub use extract::{extract as extract_document_text, ExtractedText, MAX_EXTRACT_BYTES};
pub use filestore::{BlobStore, CHUNK_BYTES, FILES_DIR, MAX_DOCUMENT_BYTES};
pub use handlers::{detect, PreviewKind};
pub use preview::{TablePreview, TableSheet, MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
pub use session::{
    cleanup_open_directories, is_lock_file, open_root, EditingSession, EditingSessions, LockWatch,
    SessionSync, SessionView, LOCK_GONE_MS, SESSION_MAX_MS,
};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{now_ms, parse_uuid, Workspace, TRASH_RETENTION_MS};
use crate::domain::markdown_to_page;
use crate::domain::semantic;
use crate::Error;
use crate::Result;

/// Documents in the trash are removed for good after this long.
pub const MAX_DOCUMENT_NAME_CHARS: usize = 200;
pub const MAX_FOLDER_NAME_CHARS: usize = 120;
pub const MAX_TAG_CHARS: usize = 40;
/// How many versions Horus keeps per document. The current one is never pruned.
pub const VERSIONS_KEPT: usize = 25;
/// Documents one text-extraction call takes from the database. Extraction
/// itself runs outside the vault lock in the desktop layer.
pub const TEXT_BATCH: usize = 4;
/// Documents one embedding call indexes.
pub const DOCUMENT_EMBED_BATCH: usize = 4;
/// Most text one door `get_document_text` returns.
pub const MAX_DOOR_TEXT_CHARS: usize = 200_000;
/// Largest document handed to the webview for a preview.
pub const MAX_PREVIEW_BYTES: u64 = 64 * 1024 * 1024;

const DOCUMENT_COLUMNS: &str = "id, name, kind, mime, size, current_version, folder_id, private, \
     created_at, updated_at, deleted_at";

/// One document, as the list, the detail view and the door show it. No path:
/// the webview never learns where the encrypted store lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentSummary {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub mime: String,
    pub size: i64,
    pub current_version: i64,
    pub folder_id: Option<Uuid>,
    pub private: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// Set while the document is in the trash.
    pub deleted_at: Option<i64>,
    pub tags: Vec<String>,
    /// `pdf`, `html`, `table`, `image` or `none`.
    pub preview: &'static str,
    /// Whether the system editor can open it and save back.
    pub opens_externally: bool,
}

/// One stored version of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentVersion {
    pub id: Uuid,
    pub number: i64,
    pub size: i64,
    pub sha256: String,
    pub created_at: i64,
    /// `import`, `external_edit` or `restore`.
    pub source: String,
}

/// A folder in the Documents tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentFolder {
    pub id: Uuid,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub position: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A document found by words in its name or extracted text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentHit {
    pub document: DocumentSummary,
    /// Matched words sit between U+0002 and U+0003, like a page search hit.
    pub snippet: String,
}

/// A document found by meaning.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentSemanticHit {
    pub document: DocumentSummary,
    pub snippet: String,
    pub score: f32,
}

/// A document whose text must be extracted. The bytes are read while the vault
/// lock is held, extraction runs after it is released.
#[derive(Debug)]
pub struct StaleDocument {
    pub id: Uuid,
    pub version_number: i64,
    pub name: String,
    pub kind: String,
    pub bytes: Vec<u8>,
}

fn summary_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentSummary> {
    let id: String = r.get(0)?;
    let folder: Option<String> = r.get(6)?;
    let kind: String = r.get(2)?;
    let handler = handlers::for_kind(&kind);
    Ok(DocumentSummary {
        id: parse_uuid(0, &id)?,
        name: r.get(1)?,
        kind,
        mime: r.get(3)?,
        size: r.get(4)?,
        current_version: r.get(5)?,
        folder_id: folder
            .as_deref()
            .map(|folder| parse_uuid(6, folder))
            .transpose()?,
        private: r.get::<_, i64>(7)? != 0,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        deleted_at: r.get(10)?,
        tags: Vec::new(),
        preview: handler.preview.as_str(),
        opens_externally: handler.opens_externally,
    })
}

fn folder_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentFolder> {
    let id: String = r.get(0)?;
    let parent: Option<String> = r.get(2)?;
    Ok(DocumentFolder {
        id: parse_uuid(0, &id)?,
        name: r.get(1)?,
        parent_id: parent
            .as_deref()
            .map(|parent| parse_uuid(2, parent))
            .transpose()?,
        position: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

/// A trimmed file name: no directory part, no control characters, bounded.
fn clean_name(name: &str) -> Result<String> {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_owned();
    let name = if name.is_empty() {
        "Untitled".to_owned()
    } else {
        name
    };
    if name.chars().count() > MAX_DOCUMENT_NAME_CHARS {
        return Err(Error::InvalidInput(format!(
            "the name is longer than {MAX_DOCUMENT_NAME_CHARS} characters"
        )));
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | '\0'))
    {
        return Err(Error::InvalidInput("that is not a document name".into()));
    }
    Ok(name)
}

fn clean_folder_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidInput("a folder needs a name".into()));
    }
    if name.chars().count() > MAX_FOLDER_NAME_CHARS {
        return Err(Error::InvalidInput(format!(
            "the folder name is longer than {MAX_FOLDER_NAME_CHARS} characters"
        )));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidInput(
            "the folder name contains a control character".into(),
        ));
    }
    Ok(name.to_owned())
}

fn clean_tag(tag: &str) -> Result<String> {
    let tag = tag.trim().trim_start_matches('#').to_lowercase();
    if tag.is_empty() || tag.chars().count() > MAX_TAG_CHARS {
        return Err(Error::InvalidInput("that is not a tag".into()));
    }
    if tag.chars().any(char::is_control) {
        return Err(Error::InvalidInput(
            "a tag cannot hold control characters".into(),
        ));
    }
    Ok(tag)
}

impl Workspace {
    fn blob_store(&self) -> BlobStore<'_> {
        BlobStore::new(&self.files_dir, &self.files_key)
    }

    /// The folder the encrypted store lives in. Used by backups only; it is
    /// never sent to the webview or the door.
    pub fn files_dir(&self) -> &Path {
        &self.files_dir
    }

    /// Copy every encrypted blob into a backup folder, byte for byte. The
    /// blobs are already encrypted, so nothing is decrypted to copy them.
    pub fn backup_files_to(&self, to: &Path) -> Result<u64> {
        self.blob_store().copy_tree(to)
    }

    fn ensure_folder(&self, folder: Uuid) -> Result<()> {
        let found: bool = self.store.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM document_folders WHERE id = ?1 AND deleted_at IS NULL)",
            [folder.to_string()],
            |r| r.get(0),
        )?;
        if found {
            Ok(())
        } else {
            Err(Error::Document("that folder does not exist".into()))
        }
    }

    /// Import one file. The bytes are encrypted as they are read; metadata is
    /// written only after the blob is safely on disk.
    pub fn import_document(
        &mut self,
        reader: impl Read,
        name: &str,
        folder: Option<Uuid>,
    ) -> Result<DocumentSummary> {
        self.import_document_limited(reader, name, folder, MAX_DOCUMENT_BYTES)
    }

    /// [`import_document`](Self::import_document) with an explicit cap, for a
    /// test that must not write 100 MB.
    pub fn import_document_limited(
        &mut self,
        reader: impl Read,
        name: &str,
        folder: Option<Uuid>,
        limit: u64,
    ) -> Result<DocumentSummary> {
        if let Some(folder) = folder {
            self.ensure_folder(folder)?;
        }
        let name = clean_name(name)?;
        let handler = handlers::detect(&name);
        let id = Uuid::now_v7();
        let version_id = Uuid::now_v7();
        let stored = self.blob_store().write_limited(
            id,
            version_id,
            reader,
            limit.min(MAX_DOCUMENT_BYTES),
        )?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO documents
             (id, name, kind, mime, size, current_version, folder_id, private,
              created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, 0, ?7, ?7, ?8, ?9)",
            params![
                id.to_string(),
                name,
                handler.kind,
                handler.mime,
                stored.size as i64,
                folder.map(|folder| folder.to_string()),
                now,
                hlc,
                device
            ],
        )?;
        tx.execute(
            "INSERT INTO document_versions
             (id, document_id, number, size, sha256, created_at, source)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, 'import')",
            params![
                version_id.to_string(),
                id.to_string(),
                stored.size as i64,
                stored.sha256,
                now
            ],
        )?;
        tx.commit()?;
        self.document(id)
    }

    /// Import a file from disk. The size is checked before anything is read.
    pub fn import_path(&mut self, path: &Path, folder: Option<Uuid>) -> Result<DocumentSummary> {
        let metadata = std::fs::metadata(path)?;
        if !metadata.is_file() {
            return Err(Error::InvalidInput("that is not a file".into()));
        }
        if metadata.len() > MAX_DOCUMENT_BYTES {
            return Err(Error::Document(format!(
                "that file is larger than {} MB",
                MAX_DOCUMENT_BYTES / (1024 * 1024)
            )));
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::InvalidInput("that file has no usable name".into()))?;
        let file = File::open(path)?;
        self.import_document(file.take(MAX_DOCUMENT_BYTES + 1), name, folder)
    }

    /// Live documents, by name, in one folder (`None` for the top level).
    pub fn list_documents(&self, folder: Option<Uuid>) -> Result<Vec<DocumentSummary>> {
        self.query_documents(
            "deleted_at IS NULL AND purged_at IS NULL AND folder_id IS ?1 \
             ORDER BY name COLLATE NOCASE, id",
            params![folder.map(|folder| folder.to_string())],
        )
    }

    /// Every live document, whatever its folder.
    pub fn all_documents(&self) -> Result<Vec<DocumentSummary>> {
        self.query_documents(
            "deleted_at IS NULL AND purged_at IS NULL ORDER BY name COLLATE NOCASE, id",
            [],
        )
    }

    /// Documents in the trash, most recently deleted first.
    pub fn list_document_trash(&self) -> Result<Vec<DocumentSummary>> {
        self.query_documents(
            "deleted_at IS NOT NULL AND purged_at IS NULL ORDER BY deleted_at DESC, id",
            [],
        )
    }

    fn query_documents(
        &self,
        filter: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<DocumentSummary>> {
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {DOCUMENT_COLUMNS} FROM documents WHERE {filter}"
        ))?;
        let rows = stmt.query_map(params, summary_from_row)?;
        let mut documents = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let tags = self.document_tags_map()?;
        for document in &mut documents {
            document.tags = tags.get(&document.id).cloned().unwrap_or_default();
        }
        Ok(documents)
    }

    fn document_tags_map(&self) -> Result<HashMap<Uuid, Vec<String>>> {
        let mut stmt = self
            .store
            .conn()
            .prepare("SELECT document_id, tag FROM document_tags ORDER BY tag")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map: HashMap<Uuid, Vec<String>> = HashMap::new();
        for row in rows {
            let (id, tag) = row?;
            if let Ok(id) = Uuid::parse_str(&id) {
                map.entry(id).or_default().push(tag);
            }
        }
        Ok(map)
    }

    /// One live document.
    pub fn document(&self, id: Uuid) -> Result<DocumentSummary> {
        let mut document = self
            .store
            .conn()
            .query_row(
                &format!(
                    "SELECT {DOCUMENT_COLUMNS} FROM documents
                     WHERE id = ?1 AND deleted_at IS NULL AND purged_at IS NULL"
                ),
                [id.to_string()],
                summary_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::Document("that document does not exist".into()))?;
        document.tags = self.document_tags(id)?;
        Ok(document)
    }

    pub fn document_tags(&self, id: Uuid) -> Result<Vec<String>> {
        let mut stmt = self
            .store
            .conn()
            .prepare("SELECT tag FROM document_tags WHERE document_id = ?1 ORDER BY tag")?;
        let rows = stmt.query_map([id.to_string()], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_document(&mut self, id: Uuid, name: &str) -> Result<DocumentSummary> {
        let name = clean_name(name)?;
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE documents SET name = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL AND purged_at IS NULL",
            params![id.to_string(), name, now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::Document("that document does not exist".into()));
        }
        // The full-text index holds the name too, so a rename is searchable at
        // once rather than after the text is next extracted.
        self.store.conn().execute(
            "UPDATE document_fts SET name = ?2 WHERE document_id = ?1",
            params![id.to_string(), name],
        )?;
        self.document(id)
    }

    /// Move a document into a folder, or to the top level with `None`.
    pub fn move_document(&mut self, id: Uuid, folder: Option<Uuid>) -> Result<DocumentSummary> {
        if let Some(folder) = folder {
            self.ensure_folder(folder)?;
        }
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE documents SET folder_id = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL AND purged_at IS NULL",
            params![
                id.to_string(),
                folder.map(|folder| folder.to_string()),
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::Document("that document does not exist".into()));
        }
        self.document(id)
    }

    /// Mark a document Private, or clear the mark. Private documents are
    /// invisible to every paired app and never named in a Life answer.
    pub fn set_document_private(&mut self, id: Uuid, private: bool) -> Result<DocumentSummary> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE documents SET private = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL AND purged_at IS NULL",
            params![
                id.to_string(),
                private as i64,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::Document("that document does not exist".into()));
        }
        self.document(id)
    }

    pub fn tag_document(&mut self, id: Uuid, tag: &str) -> Result<DocumentSummary> {
        let tag = clean_tag(tag)?;
        self.document(id)?;
        self.store.conn().execute(
            "INSERT OR IGNORE INTO document_tags (document_id, tag) VALUES (?1, ?2)",
            params![id.to_string(), tag],
        )?;
        self.document(id)
    }

    pub fn untag_document(&mut self, id: Uuid, tag: &str) -> Result<DocumentSummary> {
        let tag = tag.trim().trim_start_matches('#').to_lowercase();
        self.store.conn().execute(
            "DELETE FROM document_tags WHERE document_id = ?1 AND tag = ?2",
            params![id.to_string(), tag],
        )?;
        self.document(id)
    }

    /// Move a document to the trash. Its blobs stay until it is purged, so a
    /// restore is instant. Its search entries leave the index at once.
    pub fn trash_document(&mut self, id: Uuid) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE documents SET deleted_at = ?2, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL AND purged_at IS NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::Document("that document does not exist".into()));
        }
        self.remove_document_from_indexes(id)?;
        Ok(())
    }

    pub fn restore_document(&mut self, id: Uuid) -> Result<DocumentSummary> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE documents SET deleted_at = NULL, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NOT NULL AND purged_at IS NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::Document("that document is not in the trash".into()));
        }
        let folder: Option<String> = self.store.conn().query_row(
            "SELECT folder_id FROM documents WHERE id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if let Some(folder) = folder {
            let exists: bool = self.store.conn().query_row(
                "SELECT EXISTS (SELECT 1 FROM document_folders WHERE id = ?1 AND deleted_at IS NULL)",
                [folder],
                |r| r.get(0),
            )?;
            if !exists {
                self.store.conn_mut().execute(
                    "UPDATE documents SET folder_id = NULL WHERE id = ?1",
                    [id.to_string()],
                )?;
            }
        }
        self.document(id)
    }

    /// Remove a trashed document and every blob it holds, for good.
    pub fn purge_document(&mut self, id: Uuid) -> Result<()> {
        let versions: Vec<String> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT v.id FROM document_versions v JOIN documents d ON d.id = v.document_id
                 WHERE v.document_id = ?1",
            )?;
            let rows = stmt
                .query_map([id.to_string()], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let trashed: bool = self.store.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM documents
             WHERE id = ?1 AND deleted_at IS NOT NULL AND purged_at IS NULL)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !trashed {
            return Err(Error::Document(
                "only a document in the trash can be deleted forever".into(),
            ));
        }
        for version in &versions {
            if let Ok(version) = Uuid::parse_str(version) {
                let _ = self.blob_store().delete(version);
            }
        }
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM document_versions WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_tags WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_text WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_fts WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_index WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_embeddings WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM document_chunks WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "UPDATE documents SET purged_at = ?2, name = '', current_version = 0,
                 folder_id = NULL, private = 1 WHERE id = ?1",
            params![id.to_string(), now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Purge every document that has been in the trash longer than the
    /// retention. Called when the vault opens, like the page trash.
    pub(super) fn purge_expired_document_trash(&mut self, now: i64) -> Result<()> {
        let expired: Vec<String> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT id FROM documents
                 WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND deleted_at < ?1",
            )?;
            let rows = stmt
                .query_map([now - TRASH_RETENTION_MS], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in expired {
            if let Ok(id) = Uuid::parse_str(&id) {
                self.purge_document(id)?;
            }
        }
        Ok(())
    }

    // --- Folders -------------------------------------------------------

    /// Every live folder, in tree order.
    pub fn document_folders(&self) -> Result<Vec<DocumentFolder>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, name, parent_id, position, created_at, updated_at
             FROM document_folders WHERE deleted_at IS NULL
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], folder_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn create_document_folder(
        &mut self,
        name: &str,
        parent: Option<Uuid>,
    ) -> Result<DocumentFolder> {
        let name = clean_folder_name(name)?;
        if let Some(parent) = parent {
            self.ensure_folder(parent)?;
        }
        let position: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT position FROM document_folders
                 WHERE deleted_at IS NULL AND parent_id IS ?1
                 ORDER BY position DESC, id DESC LIMIT 1",
                [parent.map(|parent| parent.to_string())],
                |r| r.get(0),
            )
            .optional()?;
        let position = super::order::between(position.as_deref(), None)
            .ok_or_else(|| Error::InvalidInput("that place has no room left".into()))?;
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store.conn().execute(
            "INSERT INTO document_folders
             (id, name, parent_id, position, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7)",
            params![
                id.to_string(),
                name,
                parent.map(|parent| parent.to_string()),
                position,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(DocumentFolder {
            id,
            name,
            parent_id: parent,
            position,
            created_at: now,
            updated_at: now,
        })
    }

    /// Whether `folder` is inside `ancestor` (or is it).
    fn folder_inside(&self, folder: Uuid, ancestor: Uuid) -> Result<bool> {
        let mut stmt = self.store.conn().prepare(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1 UNION
                 SELECT f.parent_id FROM document_folders f JOIN up ON f.id = up.id
                 WHERE f.parent_id IS NOT NULL)
             SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)",
        )?;
        Ok(
            stmt.query_row(params![folder.to_string(), ancestor.to_string()], |r| {
                r.get::<_, i64>(0)
            })? != 0,
        )
    }

    pub fn move_document_folder(&mut self, id: Uuid, parent: Option<Uuid>) -> Result<()> {
        if let Some(parent) = parent {
            self.ensure_folder(parent)?;
            if self.folder_inside(parent, id)? {
                return Err(Error::InvalidInput(
                    "a folder cannot be moved inside itself".into(),
                ));
            }
        }
        let position: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT position FROM document_folders
                 WHERE deleted_at IS NULL AND parent_id IS ?1
                 ORDER BY position DESC, id DESC LIMIT 1",
                [parent.map(|parent| parent.to_string())],
                |r| r.get(0),
            )
            .optional()?;
        let position = super::order::between(position.as_deref(), None)
            .ok_or_else(|| Error::InvalidInput("that place has no room left".into()))?;
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE document_folders SET parent_id = ?2, position = ?3, updated_at = ?4,
                 hlc = ?5, device_id = ?6
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                parent.map(|parent| parent.to_string()),
                position,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::Document("that folder does not exist".into()));
        }
        Ok(())
    }

    pub fn rename_document_folder(&mut self, id: Uuid, name: &str) -> Result<()> {
        let name = clean_folder_name(name)?;
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE document_folders SET name = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), name, now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::Document("that folder does not exist".into()));
        }
        Ok(())
    }

    /// Delete a folder; the documents and subfolders inside it move to its
    /// parent rather than disappearing.
    pub fn delete_document_folder(&mut self, id: Uuid) -> Result<()> {
        let parent: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT parent_id FROM document_folders WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Document("that folder does not exist".into()))?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "UPDATE documents SET folder_id = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE folder_id = ?1",
            params![id.to_string(), parent.clone(), now, hlc, device],
        )?;
        tx.execute(
            "UPDATE document_folders SET parent_id = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE parent_id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), parent, now, hlc, device],
        )?;
        tx.execute(
            "UPDATE document_folders SET deleted_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1",
            params![id.to_string(), now, hlc, device],
        )?;
        tx.commit()?;
        Ok(())
    }

    // --- Versions ------------------------------------------------------

    pub fn document_versions(&self, id: Uuid) -> Result<Vec<DocumentVersion>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, number, size, sha256, created_at, source FROM document_versions
             WHERE document_id = ?1 ORDER BY number DESC",
        )?;
        let rows = stmt.query_map([id.to_string()], |r| {
            let version: String = r.get(0)?;
            Ok(DocumentVersion {
                id: parse_uuid(0, &version)?,
                number: r.get(1)?,
                size: r.get(2)?,
                sha256: r.get(3)?,
                created_at: r.get(4)?,
                source: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The current version's id, number and SHA-256.
    pub fn current_version(&self, id: Uuid) -> Result<(Uuid, i64, String)> {
        let (version, number, sha): (String, i64, String) = self
            .store
            .conn()
            .query_row(
                "SELECT v.id, v.number, v.sha256 FROM document_versions v
                 JOIN documents d ON d.id = v.document_id
                 WHERE d.id = ?1 AND d.deleted_at IS NULL AND d.purged_at IS NULL
                   AND v.number = d.current_version",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| Error::Document("that document has no current version".into()))?;
        Ok((parse_uuid(0, &version)?, number, sha))
    }

    /// The decrypted bytes of one version, by number. The current version is
    /// the number `document()` reports; the in-Horus Markdown editor reads the
    /// bytes it will edit through here, never a path to the store.
    pub fn version_bytes(&self, id: Uuid, number: i64) -> Result<Vec<u8>> {
        let version: String = self
            .store
            .conn()
            .query_row(
                "SELECT v.id FROM document_versions v
                 JOIN documents d ON d.id = v.document_id
                 WHERE d.id = ?1 AND d.deleted_at IS NULL AND d.purged_at IS NULL
                   AND v.number = ?2",
                params![id.to_string(), number],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Document("that version does not exist".into()))?;
        self.blob_store().read_all(id, parse_uuid(0, &version)?)
    }

    /// Add a new version from a reader. Returns `None` when the bytes are
    /// identical to the current version, which is what an editor's save without
    /// a real change produces.
    pub fn add_version(
        &mut self,
        id: Uuid,
        reader: impl Read,
        source: &str,
    ) -> Result<Option<DocumentVersion>> {
        if !matches!(
            source,
            "external_edit" | "horus_editor" | "restore" | "import"
        ) {
            return Err(Error::InvalidInput("that is not a version source".into()));
        }
        let (_, current_number, current_sha) = self.current_version(id)?;
        let version_id = Uuid::now_v7();
        let stored = self.blob_store().write(id, version_id, reader)?;
        if stored.sha256 == current_sha {
            let _ = self.blob_store().delete(version_id);
            return Ok(None);
        }
        let number = current_number + 1;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO document_versions
             (id, document_id, number, size, sha256, created_at, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                version_id.to_string(),
                id.to_string(),
                number,
                stored.size as i64,
                stored.sha256,
                now,
                source
            ],
        )?;
        tx.execute(
            "UPDATE documents SET size = ?2, current_version = ?3, updated_at = ?4,
                 hlc = ?5, device_id = ?6
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), stored.size as i64, number, now, hlc, device],
        )?;
        tx.commit()?;
        self.prune_versions(id)?;
        Ok(Some(DocumentVersion {
            id: version_id,
            number,
            size: stored.size as i64,
            sha256: stored.sha256,
            created_at: now,
            source: source.to_owned(),
        }))
    }

    /// Add a version from a file on disk; the editor's save comes through here.
    pub fn add_version_from_path(
        &mut self,
        id: Uuid,
        path: &Path,
        source: &str,
    ) -> Result<Option<DocumentVersion>> {
        let metadata = std::fs::metadata(path)?;
        if metadata.len() > MAX_DOCUMENT_BYTES {
            return Err(Error::Document(format!(
                "that file is larger than {} MB",
                MAX_DOCUMENT_BYTES / (1024 * 1024)
            )));
        }
        let file = File::open(path)?;
        self.add_version(id, file.take(MAX_DOCUMENT_BYTES + 1), source)
    }

    /// The current Markdown of a document, as it was stored. The bytes are the
    /// Markdown itself: nothing is parsed to read, and a save writes them back
    /// as a new version, so the editor and the store agree on one format.
    pub fn document_markdown(&self, id: Uuid) -> Result<String> {
        let document = self.document(id)?;
        if handlers::for_kind(&document.kind).preview != PreviewKind::Markdown {
            return Err(Error::InvalidInput(
                "this document is not a Markdown file".into(),
            ));
        }
        if document.size as u64 > MAX_DOCUMENT_BYTES {
            return Err(Error::Document(
                "this document is too large to edit here; open it in your editor".into(),
            ));
        }
        let (version, _, _) = self.current_version(id)?;
        let bytes = self.blob_store().read_all(id, version)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The current Markdown as Yjs state, ready for the editor: the same
    /// conversion an imported page goes through. A `[[name]]` link that names
    /// a page keeps its text; the editor shows it and a save round-trips it.
    pub fn document_markdown_state(&self, id: Uuid) -> Result<Vec<u8>> {
        let markdown = self.document_markdown(id)?;
        markdown_to_page(&markdown, &|_| None)
    }

    /// Save Markdown as a new version. Returns `None` when the bytes match the
    /// current version, so pressing Save twice makes one version, not two.
    pub fn save_document_markdown(
        &mut self,
        id: Uuid,
        markdown: &str,
    ) -> Result<Option<DocumentVersion>> {
        let document = self.document(id)?;
        if handlers::for_kind(&document.kind).preview != PreviewKind::Markdown {
            return Err(Error::InvalidInput(
                "this document is not a Markdown file".into(),
            ));
        }
        if markdown.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(Error::Document(format!(
                "that file is larger than {} MB",
                MAX_DOCUMENT_BYTES / (1024 * 1024)
            )));
        }
        self.add_version(
            id,
            std::io::Cursor::new(markdown.as_bytes().to_vec()),
            "horus_editor",
        )
    }

    /// Bring an old version back as a new version. Nothing is ever destroyed:
    /// the history only grows.
    pub fn restore_document_version(&mut self, id: Uuid, number: i64) -> Result<DocumentVersion> {
        let version_id: String = self
            .store
            .conn()
            .query_row(
                "SELECT id FROM document_versions WHERE document_id = ?1 AND number = ?2",
                params![id.to_string(), number],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Document("that version does not exist".into()))?;
        let version_id = parse_uuid(0, &version_id)?;
        // Guard the borrow of the blob store while the workspace is mutated.
        let stream = {
            let store = self.blob_store();
            store.stream(id, version_id)?
        };
        self.add_version(id, stream, "restore")?
            .ok_or_else(|| Error::Document("that version is identical to the current one".into()))
    }

    /// Keep the newest [`VERSIONS_KEPT`] versions and remove older rows and
    /// their blobs. The current version is never touched.
    fn prune_versions(&mut self, id: Uuid) -> Result<()> {
        let current: i64 = self.store.conn().query_row(
            "SELECT current_version FROM documents WHERE id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )?;
        let old: Vec<(String, i64)> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT id, number FROM document_versions
                 WHERE document_id = ?1 AND number < ?2
                 ORDER BY number DESC LIMIT -1 OFFSET ?3",
            )?;
            let rows = stmt
                .query_map(
                    params![id.to_string(), current, (VERSIONS_KEPT - 1) as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for (version, number) in old {
            if number == current {
                continue;
            }
            if let Ok(version) = Uuid::parse_str(&version) {
                let _ = self.blob_store().delete(version);
            }
            self.store
                .conn()
                .execute("DELETE FROM document_versions WHERE id = ?1", [version])?;
        }
        Ok(())
    }

    /// Write one version's plaintext into `writer`, streaming.
    pub fn export_version(&self, writer: impl Write, id: Uuid, number: Option<i64>) -> Result<u64> {
        let version: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT v.id FROM document_versions v
                 JOIN documents d ON d.id = v.document_id
                 WHERE d.id = ?1 AND d.deleted_at IS NULL AND d.purged_at IS NULL
                   AND v.number = COALESCE(?2, d.current_version)",
                params![id.to_string(), number],
                |r| r.get(0),
            )
            .optional()?;
        let version =
            version.ok_or_else(|| Error::Document("that version does not exist".into()))?;
        self.blob_store()
            .read_into(id, parse_uuid(0, &version)?, writer)
    }

    /// The current version, for the test that compares an export's hash.
    pub fn export_current(&self, writer: impl Write, id: Uuid, number: Option<i64>) -> Result<u64> {
        self.export_version(writer, id, number)
    }

    // --- Previews ------------------------------------------------------

    /// The decrypted bytes of the current version, for a preview. Capped, and
    /// only for the kinds that render straight from bytes (PDF and image).
    pub fn preview_bytes(&self, id: Uuid) -> Result<(String, Vec<u8>)> {
        let document = self.document(id)?;
        let handler = handlers::for_kind(&document.kind);
        if !matches!(handler.preview, PreviewKind::Pdf | PreviewKind::Image) {
            return Err(Error::InvalidInput(
                "this document has no byte preview".into(),
            ));
        }
        if document.size as u64 > MAX_PREVIEW_BYTES {
            return Err(Error::Document(
                "this document is too large to preview here; open it in your editor".into(),
            ));
        }
        let (version, _, _) = self.current_version(id)?;
        let bytes = self.blob_store().read_all(id, version)?;
        let mime = if handler.preview == PreviewKind::Image {
            preview::image_mime(&bytes)
                .unwrap_or("image/png")
                .to_owned()
        } else {
            handler.mime.to_owned()
        };
        Ok((mime, bytes))
    }

    /// DOCX/ODT as sanitised HTML.
    pub fn preview_html(&self, id: Uuid) -> Result<String> {
        let document = self.document(id)?;
        match handlers::for_kind(&document.kind).preview {
            PreviewKind::Html => {}
            _ => {
                return Err(Error::InvalidInput(
                    "this document has no HTML preview".into(),
                ))
            }
        }
        if document.size as u64 > MAX_PREVIEW_BYTES {
            return Err(Error::Document(
                "this document is too large to preview here; open it in your editor".into(),
            ));
        }
        let (version, _, _) = self.current_version(id)?;
        let bytes = self.blob_store().read_all(id, version)?;
        preview::to_html(&document.kind, &bytes)
    }

    /// A spreadsheet as a read-only table.
    pub fn preview_table(&self, id: Uuid) -> Result<TablePreview> {
        let document = self.document(id)?;
        if handlers::for_kind(&document.kind).preview != PreviewKind::Table {
            return Err(Error::InvalidInput(
                "this document has no table preview".into(),
            ));
        }
        if document.size as u64 > MAX_PREVIEW_BYTES {
            return Err(Error::Document(
                "this spreadsheet is too large to preview here; open it in your editor".into(),
            ));
        }
        let (version, _, _) = self.current_version(id)?;
        let bytes = self.blob_store().read_all(id, version)?;
        Ok(preview::to_table(&bytes))
    }

    // --- Text and search ----------------------------------------------

    /// One document whose text is missing or belongs to an older version, with
    /// its decrypted bytes. Extraction happens after the vault lock is released.
    pub fn next_stale_document_text(&self) -> Result<Option<StaleDocument>> {
        let stale: Option<(String, String, String, String, i64, i64)> = self
            .store
            .conn()
            .query_row(
                "SELECT d.id, d.name, d.kind, v.id, v.number, d.current_version
                 FROM documents d
                 JOIN document_versions v ON v.document_id = d.id AND v.number = d.current_version
                 LEFT JOIN document_text t ON t.document_id = d.id
                 WHERE d.deleted_at IS NULL AND d.purged_at IS NULL
                   AND (t.document_id IS NULL OR t.version_number <> d.current_version)
                 ORDER BY d.updated_at, d.id LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, name, kind, version, number, _)) = stale else {
            return Ok(None);
        };
        let id = parse_uuid(0, &id)?;
        let version = parse_uuid(3, &version)?;
        let size: i64 = self.store.conn().query_row(
            "SELECT size FROM document_versions WHERE id = ?1",
            [version.to_string()],
            |r| r.get(0),
        )?;
        // A document too large to extract is marked as having no text, so it is
        // not retried on every batch.
        let bytes = if size as u64 > MAX_EXTRACT_BYTES {
            Vec::new()
        } else {
            self.blob_store().read_all(id, version)?
        };
        Ok(Some(StaleDocument {
            id,
            version_number: number,
            name,
            kind,
            bytes,
        }))
    }

    /// Store extracted text and put it in the full-text index.
    pub fn store_document_text(
        &mut self,
        id: Uuid,
        version_number: i64,
        extracted: &ExtractedText,
    ) -> Result<()> {
        let name: String = self
            .store
            .conn()
            .query_row(
                "SELECT name FROM documents WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Document("that document does not exist".into()))?;
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO document_text
             (document_id, version_number, text, chars, truncated, extracted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(document_id) DO UPDATE SET
                 version_number = excluded.version_number,
                 text = excluded.text,
                 chars = excluded.chars,
                 truncated = excluded.truncated,
                 extracted_at = excluded.extracted_at",
            params![
                id.to_string(),
                version_number,
                extracted.text,
                extracted.text.chars().count() as i64,
                extracted.truncated as i64,
                now_ms()
            ],
        )?;
        tx.execute(
            "DELETE FROM document_fts WHERE document_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO document_fts (document_id, name, body) VALUES (?1, ?2, ?3)",
            params![id.to_string(), name, extracted.text],
        )?;
        tx.execute(
            "INSERT INTO document_index (document_id, indexed_at, version_number)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(document_id) DO UPDATE SET
                 indexed_at = excluded.indexed_at,
                 version_number = excluded.version_number",
            params![id.to_string(), now_ms(), version_number],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Extract and index a batch of documents. The desktop app uses the split
    /// calls above so extraction runs outside its vault lock; this is the
    /// straightforward path for tests and tools.
    pub fn refresh_document_text_batch(&mut self) -> Result<usize> {
        let mut done = 0;
        while done < TEXT_BATCH {
            let Some(stale) = self.next_stale_document_text()? else {
                break;
            };
            let text = extract::extract(&stale.kind, &stale.bytes);
            self.store_document_text(stale.id, stale.version_number, &text)?;
            done += 1;
        }
        Ok(done)
    }

    fn refresh_all_document_text(&mut self) -> Result<()> {
        while self.refresh_document_text_batch()? > 0 {}
        Ok(())
    }

    /// Documents whose name or extracted text matches every word of `query`.
    pub fn search_documents(&mut self, query: &str) -> Result<Vec<DocumentHit>> {
        let Some(fts) = super::index::fts_query(query) else {
            return Ok(Vec::new());
        };
        self.refresh_all_document_text()?;
        let columns = DOCUMENT_COLUMNS
            .split(", ")
            .map(|column| format!("d.{column}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {columns}, snippet(document_fts, 2, char(2), char(3), '…', 14)
             FROM document_fts JOIN documents d ON d.id = document_fts.document_id
             WHERE document_fts MATCH ?1 AND d.deleted_at IS NULL AND d.purged_at IS NULL
             ORDER BY bm25(document_fts, 0.0, 8.0, 1.0) LIMIT {}",
            super::index::MAX_SEARCH_RESULTS
        ))?;
        let rows = stmt.query_map([fts], |r| {
            Ok(DocumentHit {
                document: summary_from_row(r)?,
                snippet: r.get(DOCUMENT_COLUMNS.split(", ").count())?,
            })
        })?;
        let mut hits = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let tags = self.document_tags_map()?;
        for hit in &mut hits {
            hit.document.tags = tags.get(&hit.document.id).cloned().unwrap_or_default();
        }
        Ok(hits)
    }

    /// The extracted text of a document, without failing on a missing cache.
    pub fn extracted_text(&self, id: Uuid) -> Result<Option<String>> {
        let text: Option<(String, i64)> = self
            .store
            .conn()
            .query_row(
                "SELECT t.text, t.version_number FROM document_text t
                 JOIN documents d ON d.id = t.document_id
                 WHERE t.document_id = ?1 AND d.deleted_at IS NULL AND d.purged_at IS NULL",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let current: Option<i64> = self
            .store
            .conn()
            .query_row(
                "SELECT current_version FROM documents WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match (text, current) {
            (Some((text, version)), Some(current)) if version == current => Some(text),
            _ => None,
        })
    }

    fn remove_document_from_indexes(&self, id: Uuid) -> Result<()> {
        for table in [
            "document_fts",
            "document_index",
            "document_embeddings",
            "document_chunks",
            // The extracted text is a cache of a version; a trashed document
            // should not keep it. Restoring extracts it again.
            "document_text",
        ] {
            self.store.conn().execute(
                &format!("DELETE FROM {table} WHERE document_id = ?1"),
                [id.to_string()],
            )?;
        }
        Ok(())
    }

    /// Index at most [`DOCUMENT_EMBED_BATCH`] stale documents for search by
    /// meaning. Text must be extracted first; a document with no text is marked
    /// as indexed with zero chunks so it is not retried forever.
    pub fn refresh_document_embeddings_batch(&mut self) -> Result<usize> {
        let Some((model, dimension)) = self
            .embedder
            .as_ref()
            .map(|embedder| (embedder.model_id().to_owned(), embedder.dimension()))
        else {
            return Ok(0);
        };
        self.ensure_document_model(&model, dimension)?;
        let stale: Vec<(String, i64, i64)> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT d.id, d.current_version, d.updated_at FROM documents d
                 LEFT JOIN document_embeddings e ON e.document_id = d.id
                 WHERE d.deleted_at IS NULL AND d.purged_at IS NULL
                   AND (e.document_id IS NULL OR e.version_number <> d.current_version
                        OR e.model <> ?1)
                 ORDER BY d.updated_at, d.id LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![model, DOCUMENT_EMBED_BATCH as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut prepared = Vec::new();
        for (id, version, updated_at) in &stale {
            let document_id = parse_uuid(0, id)?;
            let text = self.extracted_text(document_id)?.unwrap_or_default();
            let chunks = semantic::chunk_text(&text);
            let texts: Vec<String> = chunks.iter().map(|chunk| chunk.text.clone()).collect();
            let vectors = if texts.is_empty() {
                Vec::new()
            } else {
                self.embedder
                    .as_mut()
                    .expect("checked above")
                    .embed(&texts)?
            };
            prepared.push((id.clone(), *version, *updated_at, chunks, vectors));
        }
        let tx = self.store.conn_mut().transaction()?;
        for (id, version, updated_at, chunks, vectors) in prepared {
            tx.execute("DELETE FROM document_chunks WHERE document_id = ?1", [&id])?;
            for (position, (chunk, vector)) in chunks.iter().zip(&vectors).enumerate() {
                tx.execute(
                    "INSERT INTO document_chunks
                     (document_id, position, text, text_hash, vector)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        id,
                        position as i64,
                        chunk.text,
                        semantic::document_text_hash(&chunk.text),
                        semantic::document_vector_to_blob(vector)
                    ],
                )?;
            }
            tx.execute(
                "INSERT INTO document_embeddings
                 (document_id, model, indexed_at, version_number, chunk_count)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(document_id) DO UPDATE SET
                     model = excluded.model,
                     indexed_at = excluded.indexed_at,
                     version_number = excluded.version_number,
                     chunk_count = excluded.chunk_count",
                params![id, model, updated_at, version, chunks.len() as i64],
            )?;
        }
        tx.commit()?;
        Ok(stale.len())
    }

    /// A different model cannot be compared with stored vectors; wipe them.
    fn ensure_document_model(&mut self, model: &str, dimension: usize) -> Result<()> {
        let stored: Option<(String, i64)> = self
            .store
            .conn()
            .query_row(
                "SELECT e.model, LENGTH(c.vector) / 4 FROM document_embeddings e
                 JOIN document_chunks c ON c.document_id = e.document_id
                 LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let mismatched = stored.is_some_and(|(stored, stored_dimension)| {
            stored != model || stored_dimension as usize != dimension
        });
        if mismatched {
            let tx = self.store.conn_mut().transaction()?;
            tx.execute("DELETE FROM document_chunks", [])?;
            tx.execute("DELETE FROM document_embeddings", [])?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Documents closest in meaning to `query`, best first.
    pub fn semantic_search_documents(
        &mut self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<DocumentSemanticHit>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        if !self.prepare_embedder()? {
            return Err(Error::Embedding(
                "the local model has not been downloaded yet".into(),
            ));
        }
        let (model, dimension) = {
            let embedder = self.embedder.as_ref().expect("prepared above");
            (embedder.model_id().to_owned(), embedder.dimension())
        };
        self.ensure_document_model(&model, dimension)?;
        let query_vector = self
            .embedder
            .as_mut()
            .expect("prepared above")
            .embed(&[query.to_owned()])?
            .remove(0);
        let chunks: Vec<(String, String, Vec<u8>)> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT c.document_id, c.text, c.vector FROM document_chunks c
                 JOIN documents d ON d.id = c.document_id
                 WHERE d.deleted_at IS NULL AND d.purged_at IS NULL",
            )?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut best: HashMap<Uuid, (f32, String)> = HashMap::new();
        for (id, text, blob) in chunks {
            let Ok(id) = Uuid::parse_str(&id) else {
                continue;
            };
            let Ok(vector) = semantic::document_blob_to_vector(&blob, dimension) else {
                continue;
            };
            let score = semantic::document_cosine(&query_vector, &vector);
            match best.get_mut(&id) {
                Some((top, _)) if *top >= score => {}
                Some(entry) => *entry = (score, text),
                None => {
                    best.insert(id, (score, text));
                }
            }
        }
        let by_id: HashMap<Uuid, DocumentSummary> = self
            .all_documents()?
            .into_iter()
            .map(|document| (document.id, document))
            .collect();
        let mut hits: Vec<DocumentSemanticHit> = best
            .into_iter()
            .filter_map(|(id, (score, text))| {
                let document = by_id.get(&id)?.clone();
                Some(DocumentSemanticHit {
                    document,
                    snippet: semantic::make_snippet(&text),
                    score,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.document.id.cmp(&b.document.id))
        });
        hits.truncate(limit.clamp(1, 30));
        Ok(hits)
    }

    /// Titles of every live document, for `[[document]]` links in a page.
    pub fn document_titles(&self) -> Result<BTreeMap<Uuid, String>> {
        let documents = self.all_documents()?;
        Ok(documents
            .into_iter()
            .map(|document| (document.id, document.name))
            .collect())
    }

    /// Live documents that are private themselves or sit under a private
    /// document by no rule (documents have no children), with their names.
    pub fn private_document_names(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .store
            .conn()
            .prepare("SELECT name FROM documents WHERE private = 1 AND deleted_at IS NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The ids of the documents a folder filter opens, for the door.
    ///
    /// `filters` holds folder ids or lower-case names. A document inside a
    /// matching folder or one of its subfolders is allowed; a document at the
    /// top level is not, because an allow-list means "only these folders".
    pub fn document_folder_allow(&self, filters: &BTreeSet<String>) -> Result<HashSet<Uuid>> {
        if filters.is_empty() {
            return Ok(self.all_documents()?.into_iter().map(|d| d.id).collect());
        }
        let folders = self.document_folders()?;
        let parents: HashMap<Uuid, Option<Uuid>> = folders
            .iter()
            .map(|folder| (folder.id, folder.parent_id))
            .collect();
        let names: HashMap<Uuid, String> = folders
            .iter()
            .map(|folder| (folder.id, folder.name.to_lowercase()))
            .collect();
        let allowed_folders: HashSet<Uuid> = folders
            .iter()
            .filter(|folder| {
                filters.contains(&folder.id.to_string())
                    || names
                        .get(&folder.id)
                        .is_some_and(|name| filters.contains(name))
            })
            .map(|folder| folder.id)
            .collect();
        // A subfolder of an allowed folder is allowed too.
        let mut open: HashSet<Uuid> = allowed_folders.clone();
        for folder in &folders {
            let mut at = folder.parent_id;
            let mut depth = 0;
            while let Some(parent) = at {
                if allowed_folders.contains(&parent) {
                    open.insert(folder.id);
                    break;
                }
                depth += 1;
                if depth > parents.len() + 1 {
                    break;
                }
                at = parents.get(&parent).copied().flatten();
            }
        }
        Ok(self
            .all_documents()?
            .into_iter()
            .filter(|document| {
                document
                    .folder_id
                    .is_some_and(|folder| open.contains(&folder))
            })
            .map(|document| document.id)
            .collect())
    }
}

impl Workspace {
    /// The extracted text of one document, extracting it now if the cache is
    /// missing or stale. Used by the door's `get_document_text`, which must
    /// answer even before the background batch reached this file.
    pub fn document_text_now(&mut self, id: Uuid) -> Result<ExtractedText> {
        let document = self.document(id)?;
        let current = document.current_version;
        if let Some((text, version, truncated)) = self
            .store
            .conn()
            .query_row(
                "SELECT text, version_number, truncated FROM document_text WHERE document_id = ?1",
                [id.to_string()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)? != 0,
                    ))
                },
            )
            .optional()?
        {
            if version == current {
                return Ok(ExtractedText { text, truncated });
            }
        }
        if !handlers::for_kind(&document.kind).extracts_text {
            return Ok(ExtractedText::empty());
        }
        let (version_id, number, _) = self.current_version(id)?;
        let bytes = if document.size as u64 > MAX_EXTRACT_BYTES {
            Vec::new()
        } else {
            self.blob_store().read_all(id, version_id)?
        };
        let text = extract::extract(&document.kind, &bytes);
        self.store_document_text(id, number, &text)?;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::semantic::FakeEmbedder;
    use crate::vault::{self, KdfParams};
    use secrecy::SecretString;
    use sha2::{Digest, Sha256};
    use std::io::Cursor;
    use std::path::Path;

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

    fn import(ws: &mut Workspace, name: &str, bytes: &[u8]) -> DocumentSummary {
        ws.import_document(&mut Cursor::new(bytes.to_vec()), name, None)
            .unwrap()
    }

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// A DOCX with one paragraph, for extraction tests.
    fn docx(words: &str) -> Vec<u8> {
        use std::io::Write;
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            writer
                .start_file(
                    "word/document.xml",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            write!(
                writer,
                r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>{words}</w:t></w:r></w:p></w:body></w:document>"#
            )
            .unwrap();
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn blob_count(ws: &Workspace) -> usize {
        let mut count = 0;
        let mut stack = vec![ws.files_dir().to_owned()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("hrs") {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn import_and_export_give_the_identical_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let original = b"%PDF-1.7 not really a pdf, but bytes are bytes".repeat(400);
        let document = import(&mut ws, "Essay.pdf", &original);
        assert_eq!(document.kind, "pdf");
        assert_eq!(document.mime, "application/pdf");
        assert_eq!(document.size as usize, original.len());
        assert_eq!(document.preview, "pdf");
        assert!(document.opens_externally);

        let mut exported = Vec::new();
        ws.export_current(&mut exported, document.id, None).unwrap();
        assert_eq!(exported, original);
        assert_eq!(sha(&exported), sha(&original));
        assert_eq!(
            ws.document_versions(document.id).unwrap()[0].sha256,
            sha(&original)
        );

        // The first version can be exported by number too.
        let mut first = Vec::new();
        ws.export_current(&mut first, document.id, Some(1)).unwrap();
        assert_eq!(first, original);
        assert!(ws
            .export_current(&mut Vec::new(), document.id, Some(99))
            .is_err());
    }

    #[test]
    fn the_size_cap_is_a_hundred_megabytes_and_refuses_before_reading() {
        assert_eq!(MAX_DOCUMENT_BYTES, 100 * 1024 * 1024);
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let error = ws
            .import_document_limited(&mut Cursor::new(vec![0u8; 4096]), "too-big.pdf", None, 1024)
            .unwrap_err();
        assert!(matches!(error, Error::Document(_)), "{error}");
        assert_eq!(blob_count(&ws), 0, "a refused import leaves no blob");

        // A file whose declared size is over the cap is refused before it is
        // read. A sparse file makes the test cheap.
        let big = dir.path().join("big.bin");
        let file = File::create(&big).unwrap();
        file.set_len(MAX_DOCUMENT_BYTES + 1).unwrap();
        drop(file);
        let error = ws.import_path(&big, None).unwrap_err();
        assert!(matches!(error, Error::Document(_)), "{error}");
        assert!(error.to_string().contains("100 MB"), "{error}");
    }

    #[test]
    fn folders_nest_and_a_deleted_folder_keeps_its_documents() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_document_folder("School", None).unwrap();
        let chem = ws
            .create_document_folder("Chemistry", Some(school.id))
            .unwrap();
        let document = ws
            .import_document(
                &mut Cursor::new(b"notes".to_vec()),
                "notes.docx",
                Some(chem.id),
            )
            .unwrap();
        assert_eq!(document.folder_id, Some(chem.id));
        assert_eq!(ws.list_documents(Some(chem.id)).unwrap().len(), 1);
        assert!(ws.list_documents(None).unwrap().is_empty());

        // A folder cannot be moved inside itself.
        assert!(matches!(
            ws.move_document_folder(school.id, Some(chem.id)),
            Err(Error::InvalidInput(_))
        ));
        ws.move_document_folder(chem.id, None).unwrap();

        // Deleting a folder moves its documents and children to its parent.
        ws.delete_document_folder(chem.id).unwrap();
        let document = ws.document(document.id).unwrap();
        assert_eq!(document.folder_id, None);
        assert_eq!(ws.document_folders().unwrap().len(), 1);
        // Restoring a document whose folder is gone puts it at the top level.
        ws.trash_document(document.id).unwrap();
        ws.restore_document(document.id).unwrap();
        assert_eq!(ws.document(document.id).unwrap().folder_id, None);
    }

    #[test]
    fn tags_rename_private_and_search_by_words() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = ws
            .import_document(
                &mut Cursor::new(docx("the colorimeter measured absorbance").to_vec()),
                "Investigation.docx",
                None,
            )
            .unwrap();
        ws.rename_document(document.id, "Chemistry investigation")
            .unwrap();
        ws.tag_document(document.id, "#School").unwrap();
        ws.set_document_private(document.id, true).unwrap();
        let saved = ws.document(document.id).unwrap();
        assert_eq!(saved.tags, ["school"]);
        assert!(saved.private);
        assert_eq!(
            ws.private_document_names().unwrap(),
            ["Chemistry investigation"]
        );

        // Text extraction and full-text search, by body and by name.
        let indexed = ws.refresh_document_text_batch().unwrap();
        assert_eq!(indexed, 1);
        let hits = ws.search_documents("colorimeter").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].document.id, document.id);
        assert!(hits[0].snippet.contains("colorimeter"));
        assert_eq!(ws.search_documents("Chemistry").unwrap().len(), 1);
        assert!(ws.search_documents("absentword").unwrap().is_empty());

        // A rename is searchable immediately, before any re-extraction.
        ws.rename_document(document.id, "Renamed investigation")
            .unwrap();
        assert_eq!(ws.search_documents("Renamed").unwrap().len(), 1);

        ws.untag_document(document.id, "school").unwrap();
        assert!(ws.document(document.id).unwrap().tags.is_empty());
        ws.set_document_private(document.id, false).unwrap();
        assert!(ws.private_document_names().unwrap().is_empty());
    }

    #[test]
    fn a_new_version_re_extracts_and_a_trashed_document_leaves_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = ws
            .import_document(
                &mut Cursor::new(docx("first marker").to_vec()),
                "Notes.docx",
                None,
            )
            .unwrap();
        ws.refresh_document_text_batch().unwrap();
        assert_eq!(ws.search_documents("first").unwrap().len(), 1);

        ws.add_version(document.id, &docx("second marker")[..], "external_edit")
            .unwrap();
        ws.refresh_document_text_batch().unwrap();
        assert!(
            ws.search_documents("first").unwrap().is_empty(),
            "old text is gone"
        );
        assert_eq!(ws.search_documents("second").unwrap().len(), 1);

        ws.trash_document(document.id).unwrap();
        assert!(ws.search_documents("second").unwrap().is_empty());
        assert!(ws.document(document.id).is_err());
        let text_rows: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM document_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(text_rows, 0);
    }

    #[test]
    fn versions_are_pruned_to_twenty_five_and_restore_never_destroys() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "history.txt", b"version 0");
        for n in 1..35 {
            let bytes = format!("version {n}").into_bytes();
            assert!(ws
                .add_version(document.id, &bytes[..], "external_edit")
                .unwrap()
                .is_some());
        }
        let versions = ws.document_versions(document.id).unwrap();
        assert_eq!(versions.len(), VERSIONS_KEPT);
        let current = ws.document(document.id).unwrap().current_version;
        assert_eq!(
            versions[0].number, current,
            "the current version is present"
        );
        assert_eq!(versions[0].number, 35);
        assert_eq!(versions.last().unwrap().number, 11);
        assert_eq!(blob_count(&ws), VERSIONS_KEPT, "old blobs are removed too");

        // Restoring version 20 makes version 36 and keeps everything else.
        let restored = ws.restore_document_version(document.id, 20).unwrap();
        assert_eq!(restored.number, 36);
        assert_eq!(restored.source, "restore");
        let mut bytes = Vec::new();
        ws.export_current(&mut bytes, document.id, Some(36))
            .unwrap();
        assert_eq!(bytes, b"version 19");
        assert_eq!(
            ws.document_versions(document.id).unwrap().len(),
            VERSIONS_KEPT
        );
        assert!(ws.restore_document_version(document.id, 999).is_err());
    }

    #[test]
    fn an_identical_new_version_is_not_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "same.txt", b"same bytes");
        assert!(ws
            .add_version(document.id, &b"same bytes"[..], "external_edit")
            .unwrap()
            .is_none());
        assert_eq!(ws.document_versions(document.id).unwrap().len(), 1);
        assert_eq!(blob_count(&ws), 1, "the duplicate blob is removed");
    }

    #[test]
    fn trash_restore_and_purge_remove_the_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "gone.txt", b"delete me");
        assert_eq!(blob_count(&ws), 1);

        // A live document cannot be purged.
        assert!(ws.purge_document(document.id).is_err());
        ws.trash_document(document.id).unwrap();
        assert_eq!(ws.list_document_trash().unwrap().len(), 1);
        assert_eq!(blob_count(&ws), 1, "trash keeps the bytes for a restore");

        ws.restore_document(document.id).unwrap();
        assert!(ws.list_document_trash().unwrap().is_empty());
        ws.trash_document(document.id).unwrap();
        ws.purge_document(document.id).unwrap();
        assert_eq!(blob_count(&ws), 0, "delete forever removes the blobs");
        assert!(ws.list_document_trash().unwrap().is_empty());
        assert!(ws.document(document.id).is_err());
    }

    #[test]
    fn old_document_trash_is_purged_when_the_vault_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let old = import(&mut ws, "old.txt", b"old");
        let recent = import(&mut ws, "recent.txt", b"recent");
        ws.trash_document(old.id).unwrap();
        ws.trash_document(recent.id).unwrap();
        ws.store()
            .conn()
            .execute(
                "UPDATE documents SET deleted_at = deleted_at - ?2 WHERE id = ?1",
                params![old.id.to_string(), TRASH_RETENTION_MS + 1000],
            )
            .unwrap();
        drop(ws);
        let ws = Workspace::open(
            vault::unlock(
                dir.path(),
                &SecretString::from("correct horse battery".to_owned()),
            )
            .unwrap(),
        )
        .unwrap();
        let trash = ws.list_document_trash().unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, recent.id);
        assert_eq!(blob_count(&ws), 1);
    }

    #[test]
    fn text_extraction_batches_through_the_split_api() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        for n in 0..(TEXT_BATCH + 2) {
            import(
                &mut ws,
                &format!("note{n}.docx"),
                &docx(&format!("body {n}")),
            );
        }
        let mut done = 0;
        while let Some(stale) = ws.next_stale_document_text().unwrap() {
            let text = ExtractedText {
                text: extract::extract(&stale.kind, &stale.bytes).text,
                truncated: false,
            };
            ws.store_document_text(stale.id, stale.version_number, &text)
                .unwrap();
            done += 1;
        }
        assert_eq!(done, TEXT_BATCH + 2);
        assert!(ws.next_stale_document_text().unwrap().is_none());
    }

    #[test]
    fn documents_are_searchable_by_meaning_as_a_separate_source() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let doc = ws
            .import_document(
                &mut Cursor::new(docx("a colorimeter measures absorbance").to_vec()),
                "investigation.docx",
                None,
            )
            .unwrap();
        import(&mut ws, "shopping.txt", b"flour water yeast salt");
        ws.refresh_document_text_batch().unwrap();
        while ws.refresh_document_embeddings_batch().unwrap() == DOCUMENT_EMBED_BATCH {}

        let hits = ws.semantic_search_documents("colorimeter", 5).unwrap();
        assert!(!hits.is_empty());
        assert_eq!(hits[0].document.id, doc.id);
        assert!(hits[0].snippet.contains("colorimeter"));
        // The page semantic index never holds a document.
        assert!(ws
            .semantic_search("colorimeter", 5, &|_| true)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn documents_and_keys_stay_out_of_each_other() {
        use crate::domain::{KeyInput, KeyKind, Secret};

        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "Salary review.pdf", b"documents stay here");
        let key = ws
            .create_key(KeyInput {
                name: "Bank login".to_owned(),
                kind: KeyKind::Password,
                username: None,
                url: None,
                secret: Secret::new("KeySecretMarker-7a1e"),
                notes: None,
                used_by: None,
            })
            .unwrap();

        // Neither search finds the other section's rows.
        ws.refresh_document_text_batch().unwrap();
        assert!(ws.search_documents("Bank login").unwrap().is_empty());
        assert!(ws.search_keys("Salary review").unwrap().is_empty());
        assert!(ws.search_documents("KeySecretMarker").unwrap().is_empty());

        // The Keys list never names a document, and the document list never
        // names a key.
        let keys = serde_json::to_string(&ws.list_keys().unwrap()).unwrap();
        assert!(!keys.contains("Salary review"));
        assert!(!keys.contains("documents stay here"));
        let documents = serde_json::to_string(&ws.all_documents().unwrap()).unwrap();
        assert!(!documents.contains("Bank login"));
        assert!(!documents.contains("KeySecretMarker"));
        assert_eq!(ws.get_key(key.id).unwrap().name, "Bank login");
        assert_eq!(ws.document(document.id).unwrap().name, "Salary review.pdf");

        // Purging the document leaves the key alone, and the other way round.
        ws.trash_document(document.id).unwrap();
        ws.purge_document(document.id).unwrap();
        assert_eq!(
            ws.key_secret(key.id).unwrap().expose(),
            "KeySecretMarker-7a1e"
        );
        assert!(ws.all_documents().unwrap().is_empty());
    }

    #[test]
    fn folder_allow_lists_open_a_folder_and_its_children_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let school = ws.create_document_folder("School", None).unwrap();
        let chem = ws
            .create_document_folder("Chemistry", Some(school.id))
            .unwrap();
        let inside = ws
            .import_document(&mut Cursor::new(b"a".to_vec()), "ia.pdf", Some(chem.id))
            .unwrap();
        let outside = import(&mut ws, "other.pdf", b"b");

        let allow = ws
            .document_folder_allow(&BTreeSet::from(["school".to_owned()]))
            .unwrap();
        assert!(
            allow.contains(&inside.id),
            "a child folder is inside the allow-list"
        );
        assert!(!allow.contains(&outside.id), "top-level documents are not");
        let none = ws.document_folder_allow(&BTreeSet::new()).unwrap();
        assert!(none.contains(&inside.id) && none.contains(&outside.id));
    }

    #[test]
    fn a_backup_carries_the_documents_and_a_restore_brings_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let kept = import(&mut ws, "kept.pdf", b"before the backup");
        let backup = ws.backup(dir.path()).unwrap();
        import(&mut ws, "later.pdf", b"after the backup");
        drop(ws);

        crate::domain::restore_backup(dir.path(), &backup.name).unwrap();
        let ws = Workspace::open(
            vault::unlock(
                dir.path(),
                &SecretString::from("correct horse battery".to_owned()),
            )
            .unwrap(),
        )
        .unwrap();
        let documents = ws.all_documents().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id, kept.id);
        let mut bytes = Vec::new();
        ws.export_current(&mut bytes, kept.id, None).unwrap();
        assert_eq!(bytes, b"before the backup");

        // The backup's copy of the store never held plaintext.
        let marker = b"before the backup";
        for entry in walk(&dir.path().join("backups")) {
            let bytes = std::fs::read(&entry).unwrap();
            assert!(
                !bytes.windows(marker.len()).any(|window| window == marker),
                "a backup leaked document plaintext into {}",
                entry.display()
            );
        }
    }

    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        let mut stack = vec![dir.to_owned()];
        while let Some(next) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(next) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn markdown_documents_read_and_write_versions_through_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "notes.md", b"# First draft\n\nHello.");

        assert_eq!(
            ws.document_markdown(document.id).unwrap(),
            "# First draft\n\nHello."
        );
        // A non-Markdown document refuses both directions.
        let pdf = import(&mut ws, "scan.pdf", b"%PDF-1.4");
        assert!(ws.document_markdown(pdf.id).is_err());
        assert!(ws.save_document_markdown(pdf.id, "no").is_err());

        // A save becomes a version with the editor as its source.
        let version = ws
            .save_document_markdown(document.id, "# First draft\n\nHello, edited.")
            .unwrap()
            .unwrap();
        assert_eq!(version.source, "horus_editor");
        assert_eq!(version.number, 2);
        assert_eq!(
            ws.document_markdown(document.id).unwrap(),
            "# First draft\n\nHello, edited."
        );

        // Saving the same bytes again dedups: one save, one version.
        assert!(ws
            .save_document_markdown(document.id, "# First draft\n\nHello, edited.")
            .unwrap()
            .is_none());
        assert_eq!(ws.document_versions(document.id).unwrap().len(), 2);
    }

    #[test]
    fn any_version_can_be_read_back_by_number() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let document = import(&mut ws, "notes.md", b"first");
        ws.save_document_markdown(document.id, "second").unwrap();
        assert_eq!(ws.version_bytes(document.id, 1).unwrap(), b"first");
        assert_eq!(ws.version_bytes(document.id, 2).unwrap(), b"second");
        assert!(ws.version_bytes(document.id, 3).is_err());
    }
}
