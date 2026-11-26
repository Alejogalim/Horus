//! What changed at a schedule sync. Each list_events answer is compared
//! against the events already stored for the source, by external id, so the
//! Organizer can show a "What changed" list instead of only a silent mirror.
//! Never run against a failed or empty feed: then nothing is compared and
//! nothing is stored.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::connectors::{ConnectorEvent, CoveredWindow};
use crate::domain::organizer::truncate_message;
use crate::domain::Workspace;
use crate::Result;

/// A sync that adds or removes at least this many events is a bulk re-import
/// and becomes one `bulk` notice instead of individual rows.
const BULK_THRESHOLD: usize = 10;

/// Change kinds as stored and shown.
pub const CHANGE_ADDED: &str = "added";
pub const CHANGE_REMOVED: &str = "removed";
pub const CHANGE_MOVED: &str = "moved";
pub const CHANGE_BULK: &str = "bulk";

/// One stored event as the classifier sees it: the fields a change can move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventSnapshot {
    pub external_id: String,
    pub title: String,
    pub start: String,
    pub end: Option<String>,
    pub location: Option<String>,
}

/// One detected change, ready to store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScheduleChange {
    pub kind: String,
    pub external_id: Option<String>,
    pub title: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl ScheduleChange {
    fn added(title: &str) -> Self {
        Self {
            kind: CHANGE_ADDED.to_owned(),
            external_id: None,
            title: Some(title.to_owned()),
            from: None,
            to: None,
        }
    }

    fn removed(title: &str) -> Self {
        Self {
            kind: CHANGE_REMOVED.to_owned(),
            external_id: None,
            title: Some(title.to_owned()),
            from: None,
            to: None,
        }
    }

    fn moved(title: &str, from: Option<String>, to: Option<String>) -> Self {
        Self {
            kind: CHANGE_MOVED.to_owned(),
            external_id: None,
            title: Some(title.to_owned()),
            from,
            to,
        }
    }

    fn bulk(added: usize, removed: usize) -> Self {
        Self {
            kind: CHANGE_BULK.to_owned(),
            external_id: None,
            title: None,
            from: Some(added.to_string()),
            to: Some(removed.to_string()),
        }
    }
}

/// What a slot showed before and shows after a move, for the UI line
/// "Maths moved 10:15 → 13:00, room B204".
fn slot_label(start: &str, end: &Option<String>, location: &Option<String>) -> String {
    let mut label = start.to_owned();
    if let Some(end) = end {
        label.push_str(&format!("–{end}"));
    }
    if let Some(location) = location {
        if !location.trim().is_empty() {
            label.push_str(&format!(", {location}"));
        }
    }
    label
}

/// Compare one sync's events against the ones stored before it. Removals are
/// only reported for events inside the window both syncs covered; the caller
/// has already filtered `old` to that intersection.
pub fn classify(old: &[EventSnapshot], fresh: &[EventSnapshot]) -> Vec<ScheduleChange> {
    let before: HashSet<&str> = old.iter().map(|e| e.external_id.as_str()).collect();
    let after: HashSet<&str> = fresh.iter().map(|e| e.external_id.as_str()).collect();

    let mut changes = Vec::new();
    for event in fresh {
        if !before.contains(event.external_id.as_str()) {
            changes.push(ScheduleChange::added(&event.title));
        }
    }
    for event in old {
        if !after.contains(event.external_id.as_str()) {
            changes.push(ScheduleChange::removed(&event.title));
        }
    }
    for new_event in fresh {
        let Some(old_event) = old.iter().find(|e| e.external_id == new_event.external_id) else {
            continue;
        };
        if old_event.start != new_event.start
            || old_event.end != new_event.end
            || old_event.location != new_event.location
        {
            let from = slot_label(&old_event.start, &old_event.end, &old_event.location);
            let to = slot_label(&new_event.start, &new_event.end, &new_event.location);
            changes.push(ScheduleChange::moved(
                &new_event.title,
                Some(from),
                Some(to),
            ));
        }
    }
    changes
}

/// Turn raw classified changes into the rows to store: a bulk re-import (a
/// first sync, or many adds and removes at once) collapses into one notice.
fn shape(changes: Vec<ScheduleChange>, first_sync: bool) -> Vec<ScheduleChange> {
    let added = changes.iter().filter(|c| c.kind == CHANGE_ADDED).count();
    let removed = changes.iter().filter(|c| c.kind == CHANGE_REMOVED).count();
    if first_sync || added + removed >= BULK_THRESHOLD {
        let mut shaped = vec![ScheduleChange::bulk(added, removed)];
        // Moves stay individual: a handful of rescheduled lessons inside a
        // re-import is exactly what the list is for.
        shaped.extend(changes.into_iter().filter(|c| c.kind == CHANGE_MOVED));
        return shaped;
    }
    changes
}

impl Workspace {
    /// Compare a fresh, validated list_events answer against the stored events
    /// for this source and store what changed. Call before `upsert_events`:
    /// an empty feed or a window older than the last good sync compares
    /// against nothing and stores nothing. Returns how many rows were stored.
    pub fn detect_event_changes(
        &mut self,
        source_id: &str,
        events: &[ConnectorEvent],
        covered: &CoveredWindow,
    ) -> Result<usize> {
        if events.is_empty() {
            // An empty answer is how a half-working feed looks, not a real
            // empty schedule: skip the comparison and the upsert keeps the
            // last good data.
            return Ok(0);
        }

        let previous = self.last_covered_window(source_id)?;
        let fresh: Vec<EventSnapshot> = events
            .iter()
            .filter(|e| !e.external_id.trim().is_empty())
            .map(|e| EventSnapshot {
                external_id: e.external_id.clone(),
                title: e.title.trim().to_owned(),
                start: e.start.clone(),
                end: e.end.clone(),
                location: e.location.clone(),
            })
            .collect();

        // Only events inside the window both syncs covered can be called
        // removed; outside it, the earlier sync simply asked about other days.
        let (old, first_sync) = match previous {
            Some((prev_from, prev_to)) => {
                let from = prev_from.max(covered.from.clone());
                let to = prev_to.min(covered.to.clone());
                let window = if from <= to {
                    self.event_snapshots(source_id, &from, &to)?
                } else {
                    Vec::new()
                };
                (window, false)
            }
            None => (Vec::new(), true),
        };

        let shaped = shape(classify(&old, &fresh), first_sync);
        self.store_event_changes(source_id, &shaped)?;
        self.store_covered_window(source_id, covered)?;
        Ok(shaped.len())
    }

    /// The stored live events of one source as snapshots, inside a window.
    fn event_snapshots(&self, source_id: &str, from: &str, to: &str) -> Result<Vec<EventSnapshot>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT external_id, title, start_at, end_at, location
             FROM events
             WHERE source_id = ?1 AND deleted_at IS NULL
               AND start_date >= ?2 AND start_date <= ?3",
        )?;
        let rows = stmt.query_map(params![source_id, from, to], |r| {
            Ok(EventSnapshot {
                external_id: r.get(0)?,
                title: r.get(1)?,
                start: r.get(2)?,
                end: r.get(3)?,
                location: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The covered window of the last good sync, if any.
    fn last_covered_window(&self, source_id: &str) -> Result<Option<(String, String)>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT covered_from, covered_to FROM sources
             WHERE id = ?1 AND deleted_at IS NULL",
        )?;
        let row = stmt
            .query_row([source_id], |r| {
                Ok::<(Option<String>, Option<String>), rusqlite::Error>((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        match row {
            Some((Some(from), Some(to))) => Ok(Some((from, to))),
            _ => Ok(None),
        }
    }

    fn store_covered_window(&mut self, source_id: &str, covered: &CoveredWindow) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        self.store.conn().execute(
            "UPDATE sources SET covered_from = ?2, covered_to = ?3,
                    updated_at = ?4, hlc = ?5, device_id = ?6
             WHERE id = ?1",
            params![
                source_id,
                covered.from,
                covered.to,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(())
    }

    fn store_event_changes(
        &mut self,
        source_id: &str,
        changes: &[ScheduleChange],
    ) -> Result<usize> {
        if changes.is_empty() {
            return Ok(0);
        }
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        for change in changes {
            tx.execute(
                "INSERT INTO schedule_changes
                     (id, source_id, kind, external_id, title, from_value, to_value,
                      detected_at, hlc, device_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    uuid::Uuid::now_v7().to_string(),
                    source_id,
                    change.kind,
                    change.external_id,
                    change.title.as_deref().map(truncate_message),
                    change.from.as_deref().map(truncate_message),
                    change.to.as_deref().map(truncate_message),
                    now,
                    hlc,
                    device
                ],
            )?;
        }
        tx.commit()?;
        Ok(changes.len())
    }

    /// The change list the Organizer shows, newest first.
    pub fn list_event_changes(&self, source_id: &str, limit: usize) -> Result<Vec<ScheduleChange>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT kind, external_id, title, from_value, to_value
             FROM schedule_changes
             WHERE source_id = ?1
             ORDER BY detected_at DESC, rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![source_id, limit as i64], |r| {
            Ok(ScheduleChange {
                kind: r.get(0)?,
                external_id: r.get(1)?,
                title: r.get(2)?,
                from: r.get(3)?,
                to: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Clear one source's change list, at the owner's request.
    pub fn clear_event_changes(&mut self, source_id: &str) -> Result<()> {
        self.store.conn().execute(
            "DELETE FROM schedule_changes WHERE source_id = ?1",
            params![source_id],
        )?;
        Ok(())
    }

    /// Changes detected at or after `since_ms`, newest first, across every
    /// source. The on-start summary reads the rows the owner has not seen.
    pub fn list_event_changes_since(
        &self,
        since_ms: i64,
        limit: usize,
    ) -> Result<Vec<ScheduleChange>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT kind, external_id, title, from_value, to_value
             FROM schedule_changes
             WHERE detected_at >= ?1
             ORDER BY detected_at DESC, rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since_ms, limit as i64], |r| {
            Ok(ScheduleChange {
                kind: r.get(0)?,
                external_id: r.get(1)?,
                title: r.get(2)?,
                from: r.get(3)?,
                to: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

/// The one-line summary the notice shows: "Maths moved 13:00" or
/// "3 new events". A bulk row carries its counts in `from`/`to`.
pub fn change_summary_line(change: &ScheduleChange) -> String {
    if change.kind == CHANGE_BULK {
        let added = change.from.as_deref().unwrap_or("0");
        let removed = change.to.as_deref().unwrap_or("0");
        let mut line = format!("{added} new {}", plural(added, "event"));
        if removed != "0" {
            line.push_str(&format!(", {removed} removed"));
        }
        return line;
    }
    if change.kind == CHANGE_MOVED {
        return format!(
            "{} moved {}",
            change.title.as_deref().unwrap_or("Event"),
            change.to.as_deref().unwrap_or("")
        );
    }
    let title = change.title.as_deref().unwrap_or("Event");
    match change.kind.as_str() {
        CHANGE_REMOVED => format!("{title} removed"),
        _ => format!("{title} added"),
    }
}

fn plural<'a>(count: &str, noun: &'a str) -> &'a str {
    if count == "1" {
        noun
    } else {
        match noun {
            "event" => "events",
            "removal" => "removals",
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::ConnectorEvent;
    use crate::vault::{self, KdfParams};
    use secrecy::SecretString;
    use std::path::Path;

    const PASS: &str = "correct horse battery";

    fn open(dir: &Path) -> Workspace {
        let pass = SecretString::from(PASS.to_owned());
        if vault::exists(dir) {
            Workspace::open(vault::unlock(dir, &pass).unwrap()).unwrap()
        } else {
            Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
        }
    }

    fn event(id: &str, title: &str, start: &str, location: Option<&str>) -> ConnectorEvent {
        ConnectorEvent {
            external_id: id.to_owned(),
            title: title.to_owned(),
            all_day: false,
            start: start.to_owned(),
            end: None,
            kind: "class".to_owned(),
            cancelled: false,
            location: location.map(|l| l.to_owned()),
            description: None,
            url: None,
            updated_at: None,
        }
    }

    fn snapshot(id: &str, title: &str, start: &str, location: Option<&str>) -> EventSnapshot {
        EventSnapshot {
            external_id: id.to_owned(),
            title: title.to_owned(),
            start: start.to_owned(),
            end: None,
            location: location.map(|l| l.to_owned()),
        }
    }

    fn covered(from: &str, to: &str) -> CoveredWindow {
        CoveredWindow {
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }

    #[test]
    fn classifies_added_removed_and_moved() {
        let old = vec![
            snapshot("kept", "Maths", "2026-11-20T10:15:00+01:00", Some("B204")),
            snapshot("gone", "History", "2026-11-20T13:00:00+01:00", None),
        ];
        let fresh = vec![
            snapshot("kept", "Maths", "2026-11-20T13:00:00+01:00", Some("B204")),
            snapshot("new", "Biology", "2026-11-21T08:15:00+01:00", None),
        ];
        let changes = classify(&old, &fresh);
        assert_eq!(changes.len(), 3);
        assert!(changes.contains(&ScheduleChange::added("Biology")));
        assert!(changes.contains(&ScheduleChange::removed("History")));
        let moved = changes
            .iter()
            .find(|c| c.kind == CHANGE_MOVED && c.title.as_deref() == Some("Maths"))
            .unwrap();
        assert_eq!(
            moved.from.as_deref(),
            Some("2026-11-20T10:15:00+01:00, B204")
        );
        assert_eq!(moved.to.as_deref(), Some("2026-11-20T13:00:00+01:00, B204"));
    }

    #[test]
    fn a_move_that_only_changes_the_room_is_detected() {
        let old = vec![snapshot(
            "r",
            "Maths",
            "2026-11-20T10:15:00+01:00",
            Some("B204"),
        )];
        let fresh = vec![snapshot(
            "r",
            "Maths",
            "2026-11-20T10:15:00+01:00",
            Some("A101"),
        )];
        let changes = classify(&old, &fresh);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, CHANGE_MOVED);
        assert_eq!(
            changes[0].from.as_deref(),
            Some("2026-11-20T10:15:00+01:00, B204")
        );
        assert_eq!(
            changes[0].to.as_deref(),
            Some("2026-11-20T10:15:00+01:00, A101")
        );
    }

    #[test]
    fn identical_feeds_produce_no_changes() {
        let events = vec![
            snapshot("a", "Maths", "2026-11-20T10:15:00+01:00", Some("B204")),
            snapshot("b", "History", "2026-11-20T13:00:00+01:00", None),
        ];
        assert!(classify(&events, &events).is_empty());
    }

    #[test]
    fn a_bulk_re_import_becomes_one_notice_and_moves_stay_individual() {
        let old: Vec<EventSnapshot> = (0..12)
            .map(|i| {
                snapshot(
                    &format!("e{i}"),
                    "Lesson",
                    "2026-11-20T10:15:00+01:00",
                    None,
                )
            })
            .collect();
        let fresh: Vec<EventSnapshot> = (10..24)
            .map(|i| {
                snapshot(
                    &format!("e{i}"),
                    "Lesson",
                    "2026-11-20T10:15:00+01:00",
                    None,
                )
            })
            .collect();
        let shaped = shape(classify(&old, &fresh), false);
        assert_eq!(shaped.len(), 1);
        assert_eq!(shaped[0].kind, CHANGE_BULK);
        assert_eq!(shaped[0].from.as_deref(), Some("12"));
        assert_eq!(shaped[0].to.as_deref(), Some("10"));

        // Moves are never collapsed, even alongside a bulk re-import.
        let mut old = old;
        old.push(snapshot("m", "Maths", "2026-11-20T09:00:00+01:00", None));
        let mut fresh = fresh;
        fresh.push(snapshot("m", "Maths", "2026-11-21T09:00:00+01:00", None));
        let shaped = shape(classify(&old, &fresh), false);
        assert_eq!(shaped.len(), 2);
        assert_eq!(shaped[1].kind, CHANGE_MOVED);
    }

    #[test]
    fn a_first_sync_is_a_bulk_notice_even_for_a_small_feed() {
        let fresh = vec![
            snapshot("a", "Maths", "2026-11-20T10:15:00+01:00", None),
            snapshot("b", "History", "2026-11-20T13:00:00+01:00", None),
        ];
        let shaped = shape(classify(&[], &fresh), true);
        assert_eq!(shaped.len(), 1);
        assert_eq!(shaped[0].kind, CHANGE_BULK);
        assert_eq!(shaped[0].from.as_deref(), Some("2"));
    }

    #[test]
    fn a_few_ordinary_changes_stay_individual() {
        let old = vec![
            snapshot("a", "Maths", "2026-11-20T10:15:00+01:00", None),
            snapshot("b", "History", "2026-11-20T13:00:00+01:00", None),
        ];
        let fresh = vec![
            snapshot("b", "History", "2026-11-20T13:00:00+01:00", None),
            snapshot("c", "Biology", "2026-11-21T08:15:00+01:00", None),
        ];
        let shaped = shape(classify(&old, &fresh), false);
        assert_eq!(shaped.len(), 2);
        assert_eq!(shaped[0].kind, CHANGE_ADDED);
        assert_eq!(shaped[1].kind, CHANGE_REMOVED);
    }

    #[test]
    fn an_empty_feed_stores_nothing_and_keeps_the_last_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        ws.upsert_events(
            crate::connectors::VKLASS_SOURCE_ID,
            &[event("a", "Maths", "2026-11-20T10:15:00+01:00", None)],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
        let stored = ws
            .detect_event_changes(
                crate::connectors::VKLASS_SOURCE_ID,
                &[],
                &covered("2026-11-01", "2026-11-30"),
            )
            .unwrap();
        assert_eq!(stored, 0);
        assert!(ws
            .list_event_changes(crate::connectors::VKLASS_SOURCE_ID, 50)
            .unwrap()
            .is_empty());
        // The covered window was not replaced: a later good sync still sees
        // this as the source's first sync.
        assert!(ws
            .last_covered_window(crate::connectors::VKLASS_SOURCE_ID)
            .unwrap()
            .is_none());
    }

    #[test]
    fn detection_runs_end_to_end_over_two_syncs() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source_id = crate::connectors::VKLASS_SOURCE_ID;
        ws.ensure_source(source_id, "vklass", "Vklass").unwrap();

        // First sync: one bulk notice, not one row per event.
        let first = vec![
            event("a", "Maths", "2026-11-20T10:15:00+01:00", Some("B204")),
            event("b", "History", "2026-11-20T13:00:00+01:00", None),
        ];
        let stored = ws
            .detect_event_changes(source_id, &first, &covered("2026-11-01", "2026-11-30"))
            .unwrap();
        assert_eq!(stored, 1);
        ws.upsert_events(source_id, &first, &covered("2026-11-01", "2026-11-30"))
            .unwrap();

        // Second sync: one lesson moved, one removed inside the overlap, one
        // new one. Nothing outside the shared window counts as removed.
        let second = vec![
            event("a", "Maths", "2026-11-20T13:00:00+01:00", Some("B204")),
            event("c", "Biology", "2026-11-21T08:15:00+01:00", None),
            // outside the first sync's window: an add, not a removal drama
            event("d", "Music", "2026-12-15T09:00:00+01:00", None),
        ];
        let stored = ws
            .detect_event_changes(source_id, &second, &covered("2026-11-15", "2026-12-20"))
            .unwrap();
        assert_eq!(stored, 4);
        ws.upsert_events(source_id, &second, &covered("2026-11-15", "2026-12-20"))
            .unwrap();

        let changes = ws.list_event_changes(source_id, 50).unwrap();
        assert_eq!(changes.len(), 5);
        // Newest first: the second sync's rows, then the first sync's bulk.
        assert_eq!(changes[0].kind, CHANGE_MOVED);
        assert_eq!(changes[1].kind, CHANGE_REMOVED);
        assert!(changes.iter().filter(|c| c.kind == CHANGE_ADDED).count() == 2);
        assert_eq!(changes[4].kind, CHANGE_BULK);

        ws.clear_event_changes(source_id).unwrap();
        assert!(ws.list_event_changes(source_id, 50).unwrap().is_empty());
    }

    #[test]
    fn changes_since_reads_new_rows_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source_id = crate::connectors::VKLASS_SOURCE_ID;
        ws.ensure_source(source_id, "vklass", "Vklass").unwrap();

        let first = vec![event("a", "Maths", "2026-11-20T10:15:00+01:00", None)];
        ws.detect_event_changes(source_id, &first, &covered("2026-11-01", "2026-11-30"))
            .unwrap();
        ws.upsert_events(source_id, &first, &covered("2026-11-01", "2026-11-30"))
            .unwrap();

        // The stored rows are detectable only after they exist: a `since`
        // from before the sync returns them, one from after returns none.
        let stored_at = ws
            .store()
            .conn()
            .query_row("SELECT max(detected_at) FROM schedule_changes", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(
            ws.list_event_changes_since(stored_at - 1, 50)
                .unwrap()
                .len(),
            1
        );
        assert!(ws
            .list_event_changes_since(stored_at + 1, 50)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn summary_lines_read_like_the_notice() {
        let moved = ScheduleChange {
            kind: CHANGE_MOVED.to_owned(),
            external_id: None,
            title: Some("Maths".to_owned()),
            from: Some("10:15".to_owned()),
            to: Some("13:00".to_owned()),
        };
        assert_eq!(change_summary_line(&moved), "Maths moved 13:00");

        let added = ScheduleChange {
            kind: CHANGE_ADDED.to_owned(),
            external_id: None,
            title: Some("Chemistry".to_owned()),
            from: None,
            to: None,
        };
        assert_eq!(change_summary_line(&added), "Chemistry added");

        let bulk = ScheduleChange {
            kind: CHANGE_BULK.to_owned(),
            external_id: None,
            title: None,
            from: Some("3".to_owned()),
            to: Some("1".to_owned()),
        };
        assert_eq!(change_summary_line(&bulk), "3 new events, 1 removed");

        let bulk_adds_only = ScheduleChange {
            kind: CHANGE_BULK.to_owned(),
            external_id: None,
            title: None,
            from: Some("1".to_owned()),
            to: Some("0".to_owned()),
        };
        assert_eq!(change_summary_line(&bulk_adds_only), "1 new event");
    }
}
