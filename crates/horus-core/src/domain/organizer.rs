//! Connector-backed sources and their events. Phase 1 mirrors the Vklass
//! schedule; notifications and messages arrive later.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, TimeZone as _};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::connectors::{stable_event_id, ConnectorEvent, CoveredWindow};

use super::{now_ms, Workspace};
use crate::{Error, Result};

/// Source states the UI understands.
pub const STATUS_IDLE: &str = "idle";
pub const STATUS_SYNCING: &str = "syncing";
pub const STATUS_READY: &str = "ready";
pub const STATUS_ERROR: &str = "error";
pub const STATUS_NEEDS_AUTH: &str = "needs_auth";

const MAX_STATUS_MESSAGE_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceSummary {
    pub id: String,
    pub connector_id: String,
    pub name: String,
    pub status: String,
    pub status_message: Option<String>,
    pub last_sync_at: Option<i64>,
    pub last_ok_at: Option<i64>,
    /// While true, nothing from this source leaves the vault through the door.
    pub hidden_from_apps: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrganizerEvent {
    pub id: String,
    pub external_id: String,
    pub title: String,
    pub all_day: bool,
    pub start: String,
    pub end: Option<String>,
    pub start_date: String,
    pub kind: String,
    pub cancelled: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
}

/// One event as the door shows it: the display name of its source rather than
/// an id, and never the connector's own `external_id` or `url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleEvent {
    pub id: String,
    pub title: String,
    pub all_day: bool,
    pub start: String,
    pub end: Option<String>,
    pub kind: String,
    pub cancelled: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub source: String,
}

/// The window a schedule sync asks the connector for.
pub fn schedule_window(days_back: i64, days_ahead: i64) -> (String, String) {
    let today = chrono::Local::now().date_naive();
    let from = today - Duration::days(days_back.max(0));
    let to = today + Duration::days(days_ahead.max(0));
    (format_date(from), format_date(to))
}

fn format_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

impl Workspace {
    pub fn ensure_source(
        &mut self,
        id: &str,
        connector_id: &str,
        name: &str,
    ) -> Result<SourceSummary> {
        if id.trim().is_empty() || connector_id.trim().is_empty() {
            return Err(Error::InvalidInput("source id is empty".into()));
        }
        let (now, hlc) = self.clock.tick();
        self.store.conn().execute(
            "INSERT INTO sources
                 (id, connector_id, display_name, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                 connector_id = excluded.connector_id,
                 display_name = excluded.display_name,
                 updated_at = excluded.updated_at,
                 hlc = excluded.hlc,
                 device_id = excluded.device_id,
                 deleted_at = NULL",
            params![id, connector_id, name, now, hlc, self.device_id.to_string()],
        )?;
        self.get_source(id)?
            .ok_or_else(|| Error::InvalidInput("source could not be stored".into()))
    }

    pub fn get_source(&self, id: &str) -> Result<Option<SourceSummary>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, connector_id, display_name, status, status_message,
                    last_sync_at, last_ok_at, hidden_from_apps
             FROM sources WHERE id = ?1 AND deleted_at IS NULL",
        )?;
        let source = stmt
            .query_row([id], |r| {
                Ok(SourceSummary {
                    id: r.get(0)?,
                    connector_id: r.get(1)?,
                    name: r.get(2)?,
                    status: r.get(3)?,
                    status_message: r.get(4)?,
                    last_sync_at: r.get(5)?,
                    last_ok_at: r.get(6)?,
                    hidden_from_apps: r.get::<_, i64>(7)? != 0,
                })
            })
            .optional()?;
        Ok(source)
    }

    /// Every live source, by name. The UI lists them and toggles each one's
    /// "Hidden from apps" switch.
    pub fn list_sources(&self) -> Result<Vec<SourceSummary>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, connector_id, display_name, status, status_message,
                    last_sync_at, last_ok_at, hidden_from_apps
             FROM sources WHERE deleted_at IS NULL
             ORDER BY display_name, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SourceSummary {
                id: r.get(0)?,
                connector_id: r.get(1)?,
                name: r.get(2)?,
                status: r.get(3)?,
                status_message: r.get(4)?,
                last_sync_at: r.get(5)?,
                last_ok_at: r.get(6)?,
                hidden_from_apps: r.get::<_, i64>(7)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Switch one source out of (or back into) what paired apps may read.
    pub fn set_source_hidden(&mut self, source_id: &str, hidden: bool) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE sources SET hidden_from_apps = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                source_id,
                hidden as i64,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("source does not exist".into()));
        }
        Ok(())
    }

    pub fn set_source_status(
        &mut self,
        source_id: &str,
        status: &str,
        message: Option<&str>,
    ) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let message = message.map(truncate_message);
        let changed = self.store.conn().execute(
            "UPDATE sources SET status = ?2, status_message = ?3, updated_at = ?4,
                    hlc = ?5, device_id = ?6
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                source_id,
                status,
                message,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("source does not exist".into()));
        }
        Ok(())
    }

    /// Store one complete list_events answer. Events inside the covered window
    /// that the connector no longer lists are tombstoned.
    pub fn upsert_events(
        &mut self,
        source_id: &str,
        events: &[ConnectorEvent],
        covered: &CoveredWindow,
    ) -> Result<usize> {
        let from = parse_date(&covered.from)?;
        let to = parse_date(&covered.to)?;
        if from > to {
            return Err(Error::InvalidInput("covered window is reversed".into()));
        }

        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        let mut seen = HashSet::with_capacity(events.len());

        for event in events {
            let external_id = event.external_id.trim();
            if external_id.is_empty() {
                continue;
            }
            let title = event.title.trim();
            let (start_date, start_ms) = parse_start(&event.start, event.all_day)?;
            let end_ms = match event.end.as_deref() {
                Some(end) if !end.trim().is_empty() => Some(parse_instant(end)?),
                _ => None,
            };
            let kind = normalize_kind(&event.kind);
            let id = stable_event_id(source_id, external_id);

            tx.execute(
                "INSERT INTO events
                     (id, source_id, external_id, title, all_day, start_at, end_at,
                      start_date, start_ms, end_ms, kind, cancelled, location,
                      description, url, source_updated_at, created_at, updated_at,
                      hlc, device_id, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                         ?14, ?15, ?16, ?17, ?17, ?18, ?19, NULL)
                 ON CONFLICT(source_id, external_id) DO UPDATE SET
                     title = excluded.title,
                     all_day = excluded.all_day,
                     start_at = excluded.start_at,
                     end_at = excluded.end_at,
                     start_date = excluded.start_date,
                     start_ms = excluded.start_ms,
                     end_ms = excluded.end_ms,
                     kind = excluded.kind,
                     cancelled = excluded.cancelled,
                     location = excluded.location,
                     description = excluded.description,
                     url = excluded.url,
                     source_updated_at = excluded.source_updated_at,
                     updated_at = excluded.updated_at,
                     hlc = excluded.hlc,
                     device_id = excluded.device_id,
                     deleted_at = NULL",
                params![
                    id,
                    source_id,
                    external_id,
                    title,
                    event.all_day,
                    event.start,
                    event.end,
                    start_date,
                    start_ms,
                    end_ms,
                    kind,
                    event.cancelled,
                    event.location,
                    event.description,
                    event.url,
                    event.updated_at,
                    now,
                    hlc,
                    device
                ],
            )?;
            seen.insert(external_id.to_owned());
        }

        let stale: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT external_id FROM events
                 WHERE source_id = ?1 AND deleted_at IS NULL
                   AND start_date >= ?2 AND start_date <= ?3",
            )?;
            let rows =
                stmt.query_map(params![source_id, covered.from, covered.to], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for external_id in stale {
            if seen.contains(&external_id) {
                continue;
            }
            tx.execute(
                "UPDATE events SET deleted_at = ?2, updated_at = ?2, hlc = ?3, device_id = ?4
                 WHERE source_id = ?1 AND external_id = ?5 AND deleted_at IS NULL",
                params![source_id, now, hlc, device, external_id],
            )?;
        }
        tx.commit()?;
        Ok(seen.len())
    }

    pub fn list_events(
        &self,
        source_id: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<OrganizerEvent>> {
        let from_date = parse_date(from)?;
        let to_date = parse_date(to)?;
        if from_date > to_date {
            return Err(Error::InvalidInput("list window is reversed".into()));
        }
        let mut stmt = self.store.conn().prepare(
            "SELECT id, external_id, title, all_day, start_at, end_at, start_date,
                    kind, cancelled, location, description, url
             FROM events
             WHERE source_id = ?1 AND deleted_at IS NULL
               AND start_date >= ?2 AND start_date <= ?3
             ORDER BY start_ms, external_id",
        )?;
        let rows = stmt.query_map(params![source_id, from, to], |r| {
            Ok(OrganizerEvent {
                id: r.get(0)?,
                external_id: r.get(1)?,
                title: r.get(2)?,
                all_day: r.get(3)?,
                start: r.get(4)?,
                end: r.get(5)?,
                start_date: r.get(6)?,
                kind: r.get(7)?,
                cancelled: r.get(8)?,
                location: r.get(9)?,
                description: r.get(10)?,
                url: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Events of every source the owner has not hidden from apps, ordered by
    /// start. The door's calendar tool is the only caller.
    pub fn list_events_visible(&self, from: &str, to: &str) -> Result<Vec<VisibleEvent>> {
        let from_date = parse_date(from)?;
        let to_date = parse_date(to)?;
        if from_date > to_date {
            return Err(Error::InvalidInput("list window is reversed".into()));
        }
        let mut stmt = self.store.conn().prepare(
            "SELECT e.id, e.title, e.all_day, e.start_at, e.end_at, e.kind, e.cancelled,
                    e.location, e.description, s.display_name
             FROM events e
             JOIN sources s ON s.id = e.source_id
             WHERE e.deleted_at IS NULL AND s.deleted_at IS NULL
               AND s.hidden_from_apps = 0
               AND e.start_date >= ?1 AND e.start_date <= ?2
             ORDER BY e.start_ms, e.id",
        )?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok(VisibleEvent {
                id: r.get(0)?,
                title: r.get(1)?,
                all_day: r.get(2)?,
                start: r.get(3)?,
                end: r.get(4)?,
                kind: r.get(5)?,
                cancelled: r.get(6)?,
                location: r.get(7)?,
                description: r.get(8)?,
                source: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every source's events, including the ones apps may not see, between
    /// two days. The owner's own `[[` menu reads this; the door does not.
    pub fn list_events_all(&self, from: &str, to: &str) -> Result<Vec<OrganizerEvent>> {
        let from_date = parse_date(from)?;
        let to_date = parse_date(to)?;
        if from_date > to_date {
            return Err(Error::InvalidInput("list window is reversed".into()));
        }
        let mut stmt = self.store.conn().prepare(
            "SELECT id, external_id, title, all_day, start_at, end_at, start_date,
                    kind, cancelled, location, description, url
             FROM events
             WHERE deleted_at IS NULL
               AND start_date >= ?1 AND start_date <= ?2
             ORDER BY start_ms, id",
        )?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok(OrganizerEvent {
                id: r.get(0)?,
                external_id: r.get(1)?,
                title: r.get(2)?,
                all_day: r.get(3)?,
                start: r.get(4)?,
                end: r.get(5)?,
                start_date: r.get(6)?,
                kind: r.get(7)?,
                cancelled: r.get(8)?,
                location: r.get(9)?,
                description: r.get(10)?,
                url: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Record the outcome of one sync attempt.
    pub fn record_sync(&mut self, source_id: &str, ok: bool, message: Option<&str>) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let message = message.map(truncate_message);
        let changed = if ok {
            self.store.conn().execute(
                "UPDATE sources SET status = ?2, status_message = NULL,
                        last_sync_at = ?3, last_ok_at = ?3, updated_at = ?3,
                        hlc = ?4, device_id = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    source_id,
                    STATUS_READY,
                    now,
                    hlc,
                    self.device_id.to_string()
                ],
            )?
        } else {
            self.store.conn().execute(
                "UPDATE sources SET status = ?2, status_message = ?3,
                        last_sync_at = ?4, updated_at = ?4, hlc = ?5, device_id = ?6
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    source_id,
                    STATUS_ERROR,
                    message,
                    now,
                    hlc,
                    self.device_id.to_string()
                ],
            )?
        };
        if changed == 0 {
            return Err(Error::InvalidInput("source does not exist".into()));
        }
        Ok(())
    }

    /// The reminder keys already shown, so a reminder fires once. Persisted,
    /// not held in memory: it must survive a lock and unlock.
    pub fn fired_reminders(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self
            .store
            .conn()
            .prepare("SELECT key FROM reminders_fired")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<std::collections::HashSet<_>>>()?)
    }

    /// Record that a reminder was shown, so the next tick stays quiet.
    pub fn mark_reminder_fired(&mut self, key: &str) -> Result<()> {
        let (now, _hlc) = self.clock.tick();
        self.store.conn().execute(
            "INSERT INTO reminders_fired (key, fired_at) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET fired_at = excluded.fired_at",
            params![key, now],
        )?;
        Ok(())
    }

    /// Drop fired keys for events that no longer exist, and any key older
    /// than the horizon can ever reach again, so the table stays small.
    pub fn prune_reminders(&mut self) -> Result<()> {
        let cutoff = now_ms() - 3 * 24 * 60 * 60 * 1000;
        self.store.conn().execute(
            "DELETE FROM reminders_fired
             WHERE fired_at < ?1
                OR key NOT IN (SELECT id || ':' || 'class-soon' FROM events WHERE deleted_at IS NULL)
                AND key NOT IN (SELECT id || ':' || 'day-before' FROM events WHERE deleted_at IS NULL)
                AND key NOT IN (SELECT id || ':' || 'hour-before' FROM events WHERE deleted_at IS NULL)",
            params![cutoff],
        )?;
        Ok(())
    }
}

fn normalize_kind(kind: &str) -> &'static str {
    match kind {
        "class" => "class",
        "exam" => "exam",
        "deadline" => "deadline",
        _ => "other",
    }
}

pub(crate) fn truncate_message(message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.chars().count() <= MAX_STATUS_MESSAGE_CHARS {
        return trimmed.to_owned();
    }
    trimmed.chars().take(MAX_STATUS_MESSAGE_CHARS).collect()
}

fn parse_date(text: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_err(|_| Error::InvalidInput(format!("not a date: {text}")))
}

fn parse_start(start: &str, all_day: bool) -> Result<(String, i64)> {
    let start = start.trim();
    if all_day || start.len() == 10 {
        let date = parse_date(start.get(0..10).unwrap_or_default())?;
        let midnight = date
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| Error::InvalidInput("invalid start date".into()))?;
        let ms = chrono::Utc.from_utc_datetime(&midnight).timestamp_millis();
        return Ok((format_date(date), ms));
    }
    let instant = DateTime::parse_from_rfc3339(start)
        .map_err(|_| Error::InvalidInput(format!("not a date-time: {start}")))?;
    Ok((
        format_date(instant.date_naive()),
        instant.timestamp_millis(),
    ))
}

fn parse_instant(text: &str) -> Result<i64> {
    let text = text.trim();
    if text.len() == 10 {
        let date = parse_date(text)?;
        let midnight = date
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| Error::InvalidInput("invalid end date".into()))?;
        return Ok(chrono::Utc.from_utc_datetime(&midnight).timestamp_millis());
    }
    DateTime::parse_from_rfc3339(text)
        .map(|instant| instant.timestamp_millis())
        .map_err(|_| Error::InvalidInput(format!("not a date-time: {text}")))
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn event(id: &str, title: &str, start: &str) -> ConnectorEvent {
        ConnectorEvent {
            external_id: id.to_owned(),
            title: title.to_owned(),
            all_day: false,
            start: start.to_owned(),
            end: None,
            kind: "class".to_owned(),
            cancelled: false,
            location: None,
            description: None,
            url: None,
            updated_at: None,
        }
    }

    fn covered(from: &str, to: &str) -> CoveredWindow {
        CoveredWindow {
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }

    #[test]
    fn upserts_lists_updates_and_removes_stale_events() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        assert_eq!(source.status, STATUS_IDLE);

        let window = covered("2026-11-01", "2026-11-30");
        let events = vec![
            event("a", "Math", "2026-11-13T09:00:00+01:00"),
            event("b", "History", "2026-11-14T10:00:00+01:00"),
            event("c", "Outside", "2026-12-10T10:00:00+01:00"),
        ];
        ws.upsert_events(&source.id, &events, &window).unwrap();
        let listed = ws
            .list_events(&source.id, "2026-11-01", "2026-11-30")
            .unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].title, "Math");

        let id = listed[0].id.clone();
        let mut renamed = event("a", "Math (moved)", "2026-11-13T11:00:00+01:00");
        renamed.cancelled = true;
        ws.upsert_events(
            &source.id,
            &[renamed, event("b", "History", "2026-11-14T10:00:00+01:00")],
            &window,
        )
        .unwrap();
        let listed = ws
            .list_events(&source.id, "2026-11-01", "2026-11-30")
            .unwrap();
        assert_eq!(listed[0].id, id, "ids are stable across syncs");
        assert_eq!(listed[0].title, "Math (moved)");
        assert!(listed[0].cancelled);

        // A complete answer without "b" tombstones it, but the event outside
        // the covered window survives until its own window is synced.
        ws.upsert_events(
            &source.id,
            &[event("a", "Math", "2026-11-13T09:00:00+01:00")],
            &window,
        )
        .unwrap();
        let listed = ws
            .list_events(&source.id, "2026-11-01", "2026-11-30")
            .unwrap();
        assert_eq!(listed.len(), 1);
        let all: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(all, 3, "tombstones stay for sync");

        ws.record_sync(&source.id, true, None).unwrap();
        let source = ws.get_source(&source.id).unwrap().unwrap();
        assert_eq!(source.status, STATUS_READY);
        assert!(source.last_ok_at.is_some());

        ws.record_sync(&source.id, false, Some("nope")).unwrap();
        let source = ws.get_source(&source.id).unwrap().unwrap();
        assert_eq!(source.status, STATUS_ERROR);
        assert_eq!(source.status_message.as_deref(), Some("nope"));
    }

    #[test]
    fn rejects_malformed_dates_and_reversed_windows() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        assert!(matches!(
            ws.upsert_events(&source.id, &[], &covered("2026-11-30", "2026-11-01")),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.upsert_events(
                &source.id,
                &[event("x", "Bad", "yesterday")],
                &covered("2026-11-01", "2026-11-30")
            ),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn all_day_events_sort_at_midnight_and_keep_the_date() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        let mut deadline = event("d", "Essay", "2026-11-20");
        deadline.all_day = true;
        ws.upsert_events(
            &source.id,
            &[deadline],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
        let listed = ws
            .list_events(&source.id, "2026-11-20", "2026-11-20")
            .unwrap();
        assert_eq!(listed[0].start_date, "2026-11-20");
        assert!(listed[0].all_day);
    }

    #[test]
    fn schedule_window_is_ordered_and_uses_iso_dates() {
        let (from, to) = schedule_window(7, 31);
        assert!(from < to);
        assert_eq!(from.len(), 10);
        assert_eq!(to.len(), 10);
        parse_date(&from).unwrap();
        parse_date(&to).unwrap();
    }

    #[test]
    fn fired_reminders_persist_and_prune() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        assert!(ws.fired_reminders().unwrap().is_empty());

        ws.mark_reminder_fired("evt-1:class-soon").unwrap();
        let fired = ws.fired_reminders().unwrap();
        assert_eq!(fired.len(), 1);
        assert!(fired.contains("evt-1:class-soon"));

        // Re-marking the same key updates it instead of failing.
        ws.mark_reminder_fired("evt-1:class-soon").unwrap();
        assert_eq!(ws.fired_reminders().unwrap().len(), 1);

        // A key whose event row is gone is pruned; one backed by a real
        // event survives.
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        ws.upsert_events(
            &source.id,
            &[event("keep", "Chemistry", "2026-11-26T09:00:00+01:00")],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
        let live = ws
            .list_events(&source.id, "2026-11-01", "2026-11-30")
            .unwrap()
            .remove(0);
        ws.mark_reminder_fired(&format!("{}:class-soon", live.id))
            .unwrap();
        ws.mark_reminder_fired("evt-gone:class-soon").unwrap();
        ws.prune_reminders().unwrap();
        let fired = ws.fired_reminders().unwrap();
        assert!(!fired.contains("evt-gone:class-soon"), "no event backs it");
        assert!(
            fired.contains(&format!("{}:class-soon", live.id)),
            "its event still exists"
        );

        // A key too old to be re-reached inside the horizon is pruned too.
        ws.store()
            .conn()
            .execute(
                "UPDATE reminders_fired SET fired_at = ?1",
                [super::super::now_ms() - 4 * 24 * 60 * 60 * 1000],
            )
            .unwrap();
        ws.prune_reminders().unwrap();
        assert!(ws.fired_reminders().unwrap().is_empty());
    }

    #[test]
    fn a_hidden_source_keeps_its_events_out_of_the_visible_feed() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let school = ws.ensure_source("vklass", "vklass", "Vklass").unwrap();
        let gmail = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        assert!(!school.hidden_from_apps);
        ws.upsert_events(
            &school.id,
            &[event("a", "Math", "2026-11-13T09:00:00+01:00")],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();
        ws.upsert_events(
            &gmail.id,
            &[event("b", "Dentist", "2026-11-14T10:00:00+01:00")],
            &covered("2026-11-01", "2026-11-30"),
        )
        .unwrap();

        let visible = ws.list_events_visible("2026-11-01", "2026-11-30").unwrap();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].source, "Vklass");
        assert_eq!(visible[1].source, "Gmail");

        ws.set_source_hidden("vklass", true).unwrap();
        assert!(ws.get_source("vklass").unwrap().unwrap().hidden_from_apps);
        let visible = ws.list_events_visible("2026-11-01", "2026-11-30").unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].title, "Dentist");

        // The window still bounds the feed for the source that stays visible.
        assert!(ws
            .list_events_visible("2026-12-01", "2026-12-31")
            .unwrap()
            .is_empty());
        assert!(matches!(
            ws.list_events_visible("2026-11-30", "2026-11-01"),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.set_source_hidden("nothing", true),
            Err(Error::InvalidInput(_))
        ));
    }
}
