//! SQLCipher connection and forward-only migrations.

use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use zeroize::Zeroizing;

use crate::vault::DatabaseKey;
use crate::{Error, Result};

/// Numbered, forward-only migrations. Never edit an applied entry; append.
const MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("migrations/0001_init.sql")),
    (2, include_str!("migrations/0002_organise.sql")),
    (3, include_str!("migrations/0003_index.sql")),
    (4, include_str!("migrations/0004_door.sql")),
    (5, include_str!("migrations/0005_inbox.sql")),
    (7, include_str!("migrations/0007_collections.sql")),
    (8, include_str!("migrations/0008_embeddings.sql")),
    (9, include_str!("migrations/0009_polish.sql")),
    (10, include_str!("migrations/0010_keys.sql")),
    (11, include_str!("migrations/0011_documents.sql")),
    (12, include_str!("migrations/0012_sources.sql")),
    (13, include_str!("migrations/0013_mail.sql")),
    (14, include_str!("migrations/0014_source_hidden.sql")),
    (15, include_str!("migrations/0015_schedule_changes.sql")),
    (16, include_str!("migrations/0016_reminders_fired.sql")),
    (17, include_str!("migrations/0017_event_links.sql")),
    (18, include_str!("migrations/0018_horus_editor_source.sql")),
];

/// One open, keyed connection. M0 uses a single connection; the writer
/// thread and read pool from the plan arrive with the first real load.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (or create) the database with the raw derived key and migrate it.
    pub fn open(path: &Path, key: &DatabaseKey) -> Result<Store> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;

        // The key must be the first statement. Raw-key syntax skips
        // SQLCipher's own KDF; Argon2id is the only hardening step.
        // Residual risk, accepted for M0: rusqlite builds the statement text
        // and a CString from it internally, so copies of the hex key outlive
        // our `Zeroizing` buffers until the allocator reuses that memory.
        // Neither `execute_batch` nor `pragma_update` avoids that; only
        // calling `sqlite3_key` through raw FFI would, at the price of
        // `unsafe` and a direct libsqlite3-sys dependency. SQLCipher keeps its
        // own copy of the key while the connection is open anyway.
        apply_key(&conn, key)?;

        // A wrong key or a non-SQLCipher file only shows up on first read.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| Error::DatabaseUnreadable)?;

        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::Crypto("could not enable WAL mode"));
        }

        let mut store = Store { conn };
        store.migrate()?;
        Ok(store)
    }

    /// Open a finished vault database read-only, with its key, and check that
    /// it opens. Used to verify a backup: no migration, no write, no WAL.
    pub fn open_read_only(path: &Path, key: &DatabaseKey) -> Result<Store> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        apply_key(&conn, key)?;
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| Error::DatabaseUnreadable)?;
        Ok(Store { conn })
    }

    /// `PRAGMA integrity_check`; the single row "ok" means healthy.
    pub fn integrity_check(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("PRAGMA integrity_check")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// `PRAGMA quick_check`; the single row "ok" means healthy.
    pub fn quick_check(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("PRAGMA quick_check")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    fn migrate(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                 version    INTEGER PRIMARY KEY NOT NULL,
                 applied_at INTEGER NOT NULL
             );",
        )?;
        // Parallel parts own different migration numbers, so the list may have
        // gaps (0005 belongs to another part, for instance). Applying every
        // version that has not run yet, rather than everything above the
        // highest one, keeps a gap from swallowing a later merge.
        let applied: std::collections::HashSet<u32> = {
            let mut stmt = self.conn.prepare("SELECT version FROM schema_migrations")?;
            let rows = stmt.query_map([], |r| r.get::<_, u32>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (version, sql) in MIGRATIONS
            .iter()
            .filter(|(version, _)| !applied.contains(version))
        {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (?1, CAST(unixepoch('subsec') * 1000 AS INTEGER))",
                [version],
            )?;
            tx.commit()?;
        }
        Ok(())
    }
}

/// Open a plain SQLite database read-only and run `PRAGMA quick_check`. Used
/// for the `projects.db` inside a backup, which has no key.
pub fn quick_check_file(path: &Path) -> Result<Vec<String>> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = conn.prepare("PRAGMA quick_check")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Send the derived key to SQLCipher. It must be the first statement on a new
/// connection.
fn apply_key(conn: &Connection, key: &DatabaseKey) -> Result<()> {
    // Residual risk, accepted: rusqlite builds the statement text and a
    // CString from it internally, so copies of the hex key outlive our
    // `Zeroizing` buffers until the allocator reuses that memory. Neither
    // `execute_batch` nor `pragma_update` avoids that; only calling
    // `sqlite3_key` through raw FFI would. SQLCipher keeps its own copy of the
    // key while the connection is open anyway.
    let hex = Zeroizing::new(
        key.expose()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    );
    let pragma = Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex.as_str()));
    conn.execute_batch(&pragma)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> DatabaseKey {
        DatabaseKey::from_bytes([b; 32])
    }

    #[test]
    fn opens_migrates_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.db");
        {
            let store = Store::open(&path, &key(1)).unwrap();
            let applied: i64 = store
                .conn()
                .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap();
            assert_eq!(applied, MIGRATIONS.len() as i64);
            let highest: u32 = store
                .conn()
                .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            // Numbers are pre-assigned across parallel parts, so the highest
            // applied version is the highest registered number, not the count.
            assert_eq!(
                highest,
                MIGRATIONS
                    .iter()
                    .map(|(version, _)| *version)
                    .max()
                    .unwrap()
            );
            let fk: i64 = store
                .conn()
                .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
                .unwrap();
            assert_eq!(fk, 1);
        }
        // Reopening does not re-run migrations.
        Store::open(&path, &key(1)).unwrap();
    }

    #[test]
    fn wrong_key_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.db");
        drop(Store::open(&path, &key(1)).unwrap());
        assert!(matches!(
            Store::open(&path, &key(2)),
            Err(Error::DatabaseUnreadable)
        ));
    }

    /// A vault that stopped at the previous version gains the new column when
    /// it next opens, and existing rows keep their default.
    #[test]
    fn a_vault_at_thirteen_upgrades_to_fourteen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.db");
        {
            let store = Store::open(&path, &key(3)).unwrap();
            store
                .conn()
                .execute(
                    "INSERT INTO sources
                         (id, connector_id, display_name, created_at, updated_at, hlc, device_id)
                     VALUES ('vklass', 'vklass', 'Vklass', 0, 0, 'x', 'd')",
                    [],
                )
                .unwrap();
            // Undo 14 to stand in for a vault written by the previous release.
            store
                .conn()
                .execute_batch(
                    "ALTER TABLE sources DROP COLUMN hidden_from_apps;
                     DELETE FROM schema_migrations WHERE version = 14;",
                )
                .unwrap();
        }

        let store = Store::open(&path, &key(3)).unwrap();
        let hidden: i64 = store
            .conn()
            .query_row("SELECT hidden_from_apps FROM sources", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            hidden, 0,
            "an existing source is visible to apps by default"
        );
        let version: u32 = store
            .conn()
            .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        // The upgrade runs every later migration, not only 14.
        assert_eq!(version, 18);
    }
}
