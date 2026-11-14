//! Projects: the one plain, unencrypted part of Horus.
//!
//! Agents read and write projects all the time, so their data lives in a plain
//! SQLite database next to the vault (`projects.db`, WAL). Nothing here is
//! encrypted; everything about a project that Horus itself keeps — the project
//! record, its folder on this device, plain notes, tags, links, tours, agent
//! activity, pending agent tours and the Projects access log — lives in this
//! database.
//!
//! Life pages that are notes of a project stay in the vault and are shown by
//! the Projects screens only while the vault is unlocked. This store never
//! reads page text.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use uuid::Uuid;

use crate::Result;

mod content;
mod folders;
mod graph;
mod migrate;
pub mod mirror;
pub mod tours;

pub use content::{
    note_title, recent_agent_nodes, target_node, ActivityEntry, AppSummary, Origin, PendingTour,
    ProjectLink, ProjectNote, ProjectTag, Tour, TourStep, MAX_ACTIVITY_KEPT, MAX_LINKS_PER_PROJECT,
    MAX_NOTES_PER_PROJECT, MAX_NOTES_TOTAL, MAX_NOTE_BYTES, MAX_NOTE_TITLE_CHARS,
    MAX_PENDING_TOURS, MAX_PENDING_TOURS_PER_PROJECT, MAX_TAGS_PER_PROJECT, MAX_TOURS_PER_PROJECT,
    MAX_TOURS_TOTAL, MAX_TOUR_STEPS, MAX_TOUR_STEP_CHARS,
};
pub use folders::{ensure_project, is_gitignored, FileEntry, MAX_DIR_ENTRIES, SKIPPED_DIRS};
pub use graph::{
    build_cross_graph, build_project_graph, CrossGraph, GraphEdge, GraphInput, GraphNode, LifeNote,
    Mention, ProjectGraph, ProjectLinkRef, ProjectNoteRef, MAX_CHILDREN, MAX_GRAPH_NODES,
};
pub use migrate::{is_migrated, migrate_from_vault, MigrationOutcome, MARKER as MIGRATION_MARKER};
pub use mirror::{
    has_projects_scope, mirror_active_count, mirror_clear, mirror_put_with_hash, mirror_row_count,
    mirror_sync,
};
pub use tours::TourStop;

/// The database file, beside the vault.
pub const DATABASE_FILE: &str = "projects.db";

/// Numbered, forward-only migrations for the plain store. Its numbering is
/// separate from the vault's, so a migration here never has to wait for a
/// number in another part of Horus.
const MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("migrations/0001_projects.sql")),
    (2, include_str!("migrations/0002_trim_mirror.sql")),
];

/// Milliseconds since the Unix epoch, the unit Horus uses everywhere.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The plain Projects database. Dropping it closes the connection.
pub struct ProjectStore {
    conn: Connection,
}

impl ProjectStore {
    /// Open (or create) `projects.db` in the data folder.
    pub fn open(data_dir: &Path) -> Result<Self> {
        Self::open_at(&data_dir.join(DATABASE_FILE))
    }

    /// Open (or create) a store at an explicit path, for tests and backups.
    pub fn open_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // A door thread and a command may write at the same moment; WAL lets a
        // reader carry on and a short wait lets the writer take its turn.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(crate::Error::InvalidInput(
                "could not put projects.db in WAL mode".into(),
            ));
        }
        let mut store = ProjectStore { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// The path this store was opened at, when it can be told.
    pub fn path(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    }

    fn migrate(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                 version    INTEGER PRIMARY KEY NOT NULL,
                 applied_at INTEGER NOT NULL
             );",
        )?;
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
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![version, now_ms()],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    /// A value in the store's own small settings table.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )?;
        Ok(())
    }
}

/// Write a consistent copy of `projects.db` into a backup folder. A plain
/// SQLite copy is enough: there is no key to carry.
pub fn backup_into(vault_dir: &Path, target_dir: &Path) -> Result<()> {
    let source = vault_dir.join(DATABASE_FILE);
    if !source.is_file() {
        return Ok(());
    }
    let target = target_dir.join(DATABASE_FILE);
    if target.exists() {
        std::fs::remove_file(&target)?;
    }
    let target_text = target
        .to_str()
        .ok_or_else(|| crate::Error::InvalidInput("the backup path is not valid text".into()))?;
    let store = ProjectStore::open_at(&source)?;
    store.conn().execute("VACUUM INTO ?1", [target_text])?;
    std::fs::File::open(&target)?.sync_all()?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub id: Uuid,
    pub name: String,
    pub created_at: i64,
    /// The folder on this device, if one is linked. Never sent through the door.
    pub path: Option<String>,
    /// Whether that folder exists right now.
    pub available: bool,
}

/// Parse a project id, with the same error shape everywhere.
pub fn parse_project_id(text: &str) -> Result<Uuid> {
    Uuid::parse_str(text).map_err(|_| crate::Error::InvalidInput("that is not a project id".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_migrates_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = ProjectStore::open(dir.path()).unwrap();
            let applied: i64 = store
                .conn()
                .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap();
            assert_eq!(applied, 2);
            let tables: Vec<String> = {
                let mut stmt = store
                    .conn()
                    .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
                    .unwrap();
                let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
                rows.collect::<rusqlite::Result<_>>().unwrap()
            };
            for table in [
                "projects",
                "project_folders",
                "project_notes",
                "project_tags",
                "project_links",
                "tours",
                "tour_steps",
                "pending_tours",
                "project_activity",
                "apps",
                "projects_door_log",
            ] {
                assert!(tables.iter().any(|name| name == table), "{table}");
            }
        }
        // Reopening does not re-run migrations, and the file opens without a
        // passphrase as any plain SQLite database does.
        ProjectStore::open(dir.path()).unwrap();
        assert!(dir.path().join(DATABASE_FILE).is_file());
    }

    #[test]
    fn the_journal_mode_is_wal_and_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(dir.path()).unwrap();
        let mode: String = store
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        assert_eq!(store.setting("migrated").unwrap(), None);
        store.set_setting("migrated", "1").unwrap();
        assert_eq!(store.setting("migrated").unwrap().as_deref(), Some("1"));
    }
}
