//! The change feed: what happened to pages, in order, with no content.
//!
//! Every mutation records one row. A client asks "what changed since this
//! cursor", gets ids, kinds and times, and calls `get_page` only for what it
//! needs. The cursor is opaque to the client: today it is a monotonic sequence
//! number, so a later cursor format cannot break a stored one.
//!
//! The log is append-only on purpose: a stored cursor keeps working because no
//! row is ever removed. Compacting to one row per page would invalidate cursors
//! older than the compaction, so that needs a retention floor and a resync
//! story first; until then the rows are cheap (an id, a kind and a time).

use rusqlite::{params, Connection};
use serde::Serialize;
use uuid::Uuid;

use crate::{Error, Result};

/// Prefix of the opaque cursor. A client must not parse it.
pub const CURSOR_PREFIX: &str = "v1:";
pub const DEFAULT_PAGE: usize = 100;
pub const MAX_PAGE: usize = 200;

/// What happened to a page. The door reports a page the app may no longer see
/// as `removed`, whatever the stored kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Created,
    Updated,
    Trashed,
    Deleted,
    /// The page was marked Private, itself or through an ancestor.
    Private,
}

impl ChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeKind::Created => "created",
            ChangeKind::Updated => "updated",
            ChangeKind::Trashed => "trashed",
            ChangeKind::Deleted => "deleted",
            ChangeKind::Private => "private",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "created" => ChangeKind::Created,
            "updated" => ChangeKind::Updated,
            "trashed" => ChangeKind::Trashed,
            "deleted" => ChangeKind::Deleted,
            "private" => ChangeKind::Private,
            _ => return None,
        })
    }
}

/// One page's latest change since the cursor. No title and no text: an id, a
/// kind and a time are enough for a reader to decide what to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub page_id: Uuid,
    pub kind: ChangeKind,
    pub at: i64,
}

/// One page of the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangePage {
    pub changes: Vec<Change>,
    pub next_cursor: String,
    pub has_more: bool,
}

/// Record one mutation. Must run in the same transaction as the change itself.
pub(crate) fn record(conn: &Connection, page_id: Uuid, kind: ChangeKind, at: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO page_changes (page_id, kind, at) VALUES (?1, ?2, ?3)",
        params![page_id.to_string(), kind.as_str(), at],
    )?;
    Ok(())
}

fn encode_cursor(seq: i64) -> String {
    format!("{CURSOR_PREFIX}{seq}")
}

/// A cursor a client stored earlier. Anything else is invalid input, never a
/// silent restart from zero.
fn parse_cursor(cursor: &str) -> Result<i64> {
    cursor
        .strip_prefix(CURSOR_PREFIX)
        .and_then(|number| number.parse::<i64>().ok())
        .filter(|seq| *seq >= 0)
        .ok_or_else(|| Error::InvalidInput("that is not a change cursor".into()))
}

/// Pages changed after `since`, one entry per page, oldest first. The last row
/// of a page wins, so a page that was created and then trashed appears once.
pub(super) fn changes_since(
    conn: &Connection,
    since: Option<&str>,
    limit: usize,
) -> Result<ChangePage> {
    let after = match since {
        Some(cursor) => parse_cursor(cursor)?,
        None => 0,
    };
    let limit = limit.clamp(1, MAX_PAGE);

    let mut stmt = conn.prepare(
        "WITH latest AS (
             SELECT page_id, MAX(seq) AS seq FROM page_changes
             WHERE seq > ?1 GROUP BY page_id
         )
         SELECT c.page_id, c.kind, c.seq, c.at
         FROM page_changes c JOIN latest l ON l.seq = c.seq
         ORDER BY c.seq LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![after, (limit + 1) as i64], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;

    let mut changes = Vec::new();
    let mut last_seq = after;
    let mut has_more = false;
    for row in rows {
        let (page_id, kind, seq, at) = row?;
        if changes.len() == limit {
            has_more = true;
            break;
        }
        let Ok(page_id) = Uuid::parse_str(&page_id) else {
            continue;
        };
        let Some(kind) = ChangeKind::parse(&kind) else {
            continue;
        };
        changes.push(Change { page_id, kind, at });
        last_seq = seq;
    }
    Ok(ChangePage {
        changes,
        next_cursor: encode_cursor(last_seq),
        has_more,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_and_junk_is_refused() {
        assert_eq!(parse_cursor(&encode_cursor(42)).unwrap(), 42);
        for bad in ["", "42", "v1:", "v1:-1", "v1:x", "v2:3"] {
            assert!(
                matches!(parse_cursor(bad), Err(Error::InvalidInput(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn unknown_kinds_are_ignored_rather_than_guessed() {
        assert_eq!(ChangeKind::parse("created"), Some(ChangeKind::Created));
        assert_eq!(ChangeKind::parse("private"), Some(ChangeKind::Private));
        assert_eq!(ChangeKind::parse("renamed"), None);
    }
}
