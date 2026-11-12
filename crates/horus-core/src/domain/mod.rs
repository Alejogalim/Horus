//! Pages and their Yjs documents.
//!
//! Page bodies are Yjs documents stored as a compacted state (`page_docs`)
//! plus appended updates (`page_updates`). This module is the only place that
//! interprets them, using `yrs`.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use secrecy::SecretString;
use serde::Serialize;
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

use crate::store::Store;
use crate::vault::{self, KdfParams, UnlockedVault};
use crate::{Error, Result};

/// Pending updates are folded into `page_docs` once a page reaches this many.
pub const COMPACT_AFTER_UPDATES: i64 = 200;
/// Largest single Yjs update accepted from the webview.
pub const MAX_UPDATE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageSummary {
    pub id: Uuid,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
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

/// An unlocked vault's data layer. Dropping it closes the database.
pub struct Workspace {
    store: Store,
    device_id: Uuid,
    clock: Hlc,
}

impl Workspace {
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
        let (unlocked, store) = vault::create_with_params(dir, passphrase, params, |u| {
            Store::open(&u.database_path, &u.database_key)
        })?;
        Self::from_store(store, unlocked.device_id)
    }

    /// Open the database of an unlocked vault. A missing database is an
    /// error: opening would silently create an empty one under the old header.
    pub fn open(vault: UnlockedVault) -> Result<Self> {
        if !vault.database_path.is_file() {
            return Err(Error::DatabaseUnreadable);
        }
        let store = Store::open(&vault.database_path, &vault.database_key)?;
        Self::from_store(store, vault.device_id)
    }

    fn from_store(store: Store, device_id: Uuid) -> Result<Self> {
        let mut clock = Hlc::new(device_id);
        let newest: Option<String> = store.conn().query_row(
            "SELECT MAX(h) FROM (
                 SELECT MAX(hlc) AS h FROM pages
                 UNION ALL SELECT MAX(hlc) FROM page_docs
                 UNION ALL SELECT MAX(hlc) FROM page_updates)",
            [],
            |r| r.get(0),
        )?;
        if let Some(newest) = newest {
            clock.seed(&newest);
        }
        Ok(Workspace {
            store,
            device_id,
            clock,
        })
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn create_page(&mut self, title: &str) -> Result<PageSummary> {
        let title = title.trim();
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(Error::InvalidInput(format!(
                "title is longer than {MAX_TITLE_CHARS} characters"
            )));
        }
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store.conn().execute(
            "INSERT INTO pages (id, title, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![id.to_string(), title, now, hlc, self.device_id.to_string()],
        )?;
        Ok(PageSummary {
            id,
            title: title.to_owned(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Live pages, oldest first (UUIDv7 order is creation order).
    pub fn list_pages(&self) -> Result<Vec<PageSummary>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, title, created_at, updated_at FROM pages
             WHERE deleted_at IS NULL ORDER BY id",
        )?;
        let rows = stmt.query_map([], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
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
                "SELECT id, title, created_at, updated_at FROM pages
                 WHERE id = ?1 AND deleted_at IS NULL",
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
}

fn summary_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PageSummary> {
    let id: String = r.get(0)?;
    Ok(PageSummary {
        id: Uuid::parse_str(&id).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        title: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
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
        let page = ws.create_page("Notes").unwrap();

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
        let page = ws.create_page("Many").unwrap();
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
        let page = ws.create_page("a").unwrap();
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
        let next = ws.create_page("b").unwrap();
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
        let page = ws.create_page("x").unwrap();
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
            ws.create_page(&"t".repeat(MAX_TITLE_CHARS + 1)),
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
        let page = ws.create_page(TITLE).unwrap();
        ws.append_update(page.id, &insert_update(&Doc::new(), 0, BODY))
            .unwrap();
        // Force the second storage path too: compacted state in page_docs.
        let page2 = ws.create_page("second").unwrap();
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
}
