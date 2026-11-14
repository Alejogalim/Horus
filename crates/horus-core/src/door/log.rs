//! The access log: which app read what, when, and how much.
//!
//! An entry records the app, the moment, the tool or resource name, how many
//! items came back and the result code. It never records page text, titles or
//! tokens, so the log can be shown next to the app without leaking the vault.
//! The log lives inside the vault, so it is encrypted like everything else.

use rusqlite::{params, Connection};
use serde::Serialize;
use uuid::Uuid;

use crate::Result;

/// How many entries the Connected apps screen shows per app.
pub const LOG_RETENTION: i64 = 200;
/// Entries kept per app in the vault; older ones are trimmed as new ones land.
const LOG_KEPT: i64 = 1000;

/// What kind of request this was. HTTP endpoints that are not tools record
/// `resource`; later parts add their own names without a schema change.
pub const KIND_TOOL: &str = "tool";
pub const KIND_RESOURCE: &str = "resource";

/// One logged request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogEntry {
    pub id: Uuid,
    pub app_id: Uuid,
    pub app_name: String,
    /// Unix milliseconds.
    pub at: i64,
    pub kind: String,
    /// The tool name, or the resource path.
    pub name: String,
    pub item_count: i64,
    /// `ok`, or one of the door error codes.
    pub result_code: String,
}

/// Write one entry and trim the app's oldest rows beyond [`LOG_KEPT`].
pub fn record(
    conn: &Connection,
    app_id: Uuid,
    now: i64,
    kind: &str,
    name: &str,
    item_count: usize,
    result_code: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO door_log (id, app_id, at, kind, name, item_count, result_code)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            Uuid::now_v7().to_string(),
            app_id.to_string(),
            now,
            kind,
            name,
            item_count as i64,
            result_code
        ],
    )?;
    conn.execute(
        "DELETE FROM door_log WHERE app_id = ?1 AND id NOT IN (
             SELECT id FROM door_log WHERE app_id = ?1 ORDER BY at DESC, id DESC LIMIT ?2
         )",
        params![app_id.to_string(), LOG_KEPT],
    )?;
    Ok(())
}

/// The app's newest entries first, at most `limit`.
pub fn for_app(conn: &Connection, app_id: Uuid, limit: i64) -> Result<Vec<LogEntry>> {
    let limit = limit.clamp(1, LOG_RETENTION);
    let mut stmt = conn.prepare(
        "SELECT l.id, l.app_id, a.name, l.at, l.kind, l.name, l.item_count, l.result_code
         FROM door_log l JOIN apps a ON a.id = l.app_id
         WHERE l.app_id = ?1 ORDER BY l.at DESC, l.id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![app_id.to_string(), limit], |r| {
        let id: String = r.get(0)?;
        let app_id: String = r.get(1)?;
        Ok(LogEntry {
            id: parse_uuid(0, &id)?,
            app_id: parse_uuid(1, &app_id)?,
            app_name: r.get(2)?,
            at: r.get(3)?,
            kind: r.get(4)?,
            name: r.get(5)?,
            item_count: r.get(6)?,
            result_code: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Drop an app's history, for a revoke the owner wants forgotten. The app row
/// stays so its name still marks anything else that refers to it.
pub fn clear(conn: &Connection, app_id: Uuid) -> Result<()> {
    conn.execute(
        "DELETE FROM door_log WHERE app_id = ?1",
        [app_id.to_string()],
    )?;
    Ok(())
}

fn parse_uuid(column: usize, text: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::{apps, scopes::AppScopes};
    use crate::store::Store;
    use crate::vault::DatabaseKey;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store =
            Store::open(&dir.path().join("v.db"), &DatabaseKey::from_bytes([9; 32])).unwrap();
        (dir, store)
    }

    #[test]
    fn entries_come_back_newest_first_and_never_hold_content() {
        let (_dir, store) = store();
        let (app, _token) =
            apps::create(store.conn(), "Claude", AppScopes::life_read(), false, 1).unwrap();
        record(store.conn(), app.id, 10, KIND_TOOL, "search", 3, "ok").unwrap();
        record(
            store.conn(),
            app.id,
            20,
            KIND_TOOL,
            "list_pages",
            0,
            "forbidden",
        )
        .unwrap();

        let entries = for_app(store.conn(), app.id, LOG_RETENTION).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "list_pages");
        assert_eq!(entries[0].result_code, "forbidden");
        assert_eq!(entries[1].item_count, 3);
        assert_eq!(entries[0].app_name, "Claude");
    }

    #[test]
    fn old_entries_are_trimmed_per_app() {
        let (_dir, store) = store();
        let (app, _token) =
            apps::create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        for n in 0..(LOG_KEPT + 25) {
            record(store.conn(), app.id, n, KIND_TOOL, "search", 0, "ok").unwrap();
        }
        let kept: i64 = store
            .conn()
            .query_row(
                "SELECT count(*) FROM door_log WHERE app_id = ?1",
                [app.id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, LOG_KEPT);
    }

    #[test]
    fn a_limit_is_respected_and_clamped() {
        let (_dir, store) = store();
        let (app, _token) =
            apps::create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        for n in 0..5 {
            record(store.conn(), app.id, n, KIND_TOOL, "search", 0, "ok").unwrap();
        }
        assert_eq!(for_app(store.conn(), app.id, 2).unwrap().len(), 2);
        assert_eq!(
            for_app(store.conn(), app.id, 10_000).unwrap().len(),
            5,
            "a huge limit is clamped, not refused"
        );
        clear(store.conn(), app.id).unwrap();
        assert!(for_app(store.conn(), app.id, 10).unwrap().is_empty());
    }
}
