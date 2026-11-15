//! Connector-backed notifications and message threads (Mail).
//!
//! Mail rows have no covered window: a sync only upserts and never tombstones
//! old items. `seen_at` is local to this device and is preserved across syncs.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::connectors::{
    stable_message_id, stable_notification_id, ConnectorMessage, ConnectorNotification,
};

use super::Workspace;
use crate::{Error, Result};

pub const MAIL_CHANNEL: &str = "inbox";
pub const MAIL_IDLE: &str = "idle";
pub const MAIL_SYNCING: &str = "syncing";
pub const MAIL_READY: &str = "ready";
pub const MAIL_ERROR: &str = "error";
pub const MAIL_NEEDS_AUTH: &str = "needs_auth";
pub const MAX_MAIL_ITEMS: usize = 500;

/// The `since` value a normal mail poll sends to the connector.
pub fn mail_since(days: i64) -> String {
    (Utc::now() - Duration::days(days.clamp(1, 3650))).to_rfc3339()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailNotification {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub external_id: String,
    pub title: String,
    pub body: Option<String>,
    pub url: Option<String>,
    pub posted_at: String,
    pub seen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailMessage {
    pub id: String,
    pub source_id: String,
    pub source_name: String,
    pub external_id: String,
    pub thread_id: String,
    pub sender: Option<String>,
    pub subject: Option<String>,
    pub body: Option<String>,
    pub sent_at: String,
    pub url: Option<String>,
    pub unread: bool,
    pub has_attachments: bool,
}

/// What one mail message sync would notify about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct MessageActivity {
    pub new_unread: usize,
    pub updated_unread: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailStatus {
    pub status: String,
    pub status_message: Option<String>,
    pub last_sync_at: Option<i64>,
    pub last_ok_at: Option<i64>,
    pub unread_notifications: i64,
    pub unread_messages: i64,
}

impl Workspace {
    /// Store one list_notifications answer. Missing rows are never deleted.
    pub fn upsert_notifications(
        &mut self,
        source_id: &str,
        notifications: &[ConnectorNotification],
    ) -> Result<usize> {
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        let mut seen = HashSet::with_capacity(notifications.len());
        for notification in notifications {
            let external_id = notification.external_id.trim();
            let title = notification.title.trim();
            if external_id.is_empty() || title.is_empty() {
                continue;
            }
            let posted = parse_instant(&notification.posted_at)?;
            let id = stable_notification_id(source_id, external_id);
            tx.execute(
                "INSERT INTO notifications
                     (id, source_id, external_id, title, body, url, posted_at, posted_ms,
                      seen_at, created_at, updated_at, hlc, device_id, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?9, ?10, ?11, NULL)
                 ON CONFLICT(source_id, external_id) DO UPDATE SET
                     title = excluded.title,
                     body = excluded.body,
                     url = excluded.url,
                     posted_at = excluded.posted_at,
                     posted_ms = excluded.posted_ms,
                     updated_at = excluded.updated_at,
                     hlc = excluded.hlc,
                     device_id = excluded.device_id,
                     deleted_at = NULL",
                params![
                    id,
                    source_id,
                    external_id,
                    title,
                    notification.body,
                    notification.url,
                    notification.posted_at,
                    posted,
                    now,
                    hlc,
                    device
                ],
            )?;
            seen.insert(external_id.to_owned());
        }
        tx.commit()?;
        Ok(seen.len())
    }

    /// Store one list_messages answer. Missing rows are never deleted.
    pub fn upsert_messages(
        &mut self,
        source_id: &str,
        messages: &[ConnectorMessage],
    ) -> Result<usize> {
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        let mut seen = HashSet::with_capacity(messages.len());
        for message in messages {
            let external_id = message.external_id.trim();
            if external_id.is_empty() {
                continue;
            }
            let thread_id = message
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(external_id);
            let sent = parse_instant(&message.sent_at)?;
            let id = stable_message_id(source_id, external_id);
            tx.execute(
                "INSERT INTO messages
                     (id, source_id, external_id, thread_id, sender, subject, body,
                      sent_at, sent_ms, url, source_unread, has_attachments, seen_at,
                      created_at, updated_at, hlc, device_id, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL,
                         ?13, ?13, ?14, ?15, NULL)
                 ON CONFLICT(source_id, external_id) DO UPDATE SET
                     thread_id = excluded.thread_id,
                     sender = excluded.sender,
                     subject = excluded.subject,
                     body = excluded.body,
                     sent_at = excluded.sent_at,
                     sent_ms = excluded.sent_ms,
                     url = excluded.url,
                     source_unread = excluded.source_unread,
                     has_attachments = excluded.has_attachments,
                     updated_at = excluded.updated_at,
                     hlc = excluded.hlc,
                     device_id = excluded.device_id,
                     deleted_at = NULL",
                params![
                    id,
                    source_id,
                    external_id,
                    thread_id,
                    message.sender,
                    message.subject,
                    message.body,
                    message.sent_at,
                    sent,
                    message.url,
                    message.unread,
                    message.has_attachments,
                    now,
                    hlc,
                    device
                ],
            )?;
            seen.insert(external_id.to_owned());
        }
        tx.commit()?;
        Ok(seen.len())
    }

    /// Compare an incoming answer with the rows already stored, before the
    /// upsert. Only unread new threads and unread threads with newer activity
    /// count; content changes at the same `sent_ms` never notify again.
    pub fn message_activity(
        &self,
        source_id: &str,
        messages: &[ConnectorMessage],
    ) -> Result<MessageActivity> {
        let mut stmt = self.store.conn().prepare(
            "SELECT sent_ms FROM messages
             WHERE source_id = ?1 AND external_id = ?2 AND deleted_at IS NULL",
        )?;
        let mut seen = HashSet::with_capacity(messages.len());
        let mut activity = MessageActivity::default();
        for message in messages {
            let external_id = message.external_id.trim();
            if external_id.is_empty() || !seen.insert(external_id) {
                continue;
            }
            let incoming = parse_instant(&message.sent_at)?;
            let stored: Option<i64> = stmt
                .query_row(params![source_id, external_id], |r| r.get(0))
                .optional()?;
            match stored {
                None if message.unread => activity.new_unread += 1,
                Some(stored) if message.unread && incoming > stored => {
                    activity.updated_unread += 1;
                }
                _ => {}
            }
        }
        Ok(activity)
    }

    pub fn list_notifications(
        &self,
        source_id: &str,
        limit: usize,
    ) -> Result<Vec<MailNotification>> {
        self.list_notifications_for(Some(source_id), limit)
    }

    /// `source_id = None` lists every source, newest first.
    pub fn list_notifications_for(
        &self,
        source_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MailNotification>> {
        let limit = limit.clamp(1, MAX_MAIL_ITEMS) as i64;
        let mut stmt = self.store.conn().prepare(
            "SELECT n.id, n.source_id, s.display_name, n.external_id, n.title, n.body,
                    n.url, n.posted_at, n.seen_at
             FROM notifications n
             JOIN sources s ON s.id = n.source_id
             WHERE n.deleted_at IS NULL AND (?1 IS NULL OR n.source_id = ?1)
             ORDER BY n.posted_ms DESC, n.external_id
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![source_id, limit], |r| {
            Ok(MailNotification {
                id: r.get(0)?,
                source_id: r.get(1)?,
                source_name: r.get(2)?,
                external_id: r.get(3)?,
                title: r.get(4)?,
                body: r.get(5)?,
                url: r.get(6)?,
                posted_at: r.get(7)?,
                seen: r.get::<_, Option<i64>>(8)?.is_some(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn list_messages(&self, source_id: &str, limit: usize) -> Result<Vec<MailMessage>> {
        self.list_messages_for(Some(source_id), limit)
    }

    /// `source_id = None` lists every source, newest first.
    pub fn list_messages_for(
        &self,
        source_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MailMessage>> {
        let limit = limit.clamp(1, MAX_MAIL_ITEMS) as i64;
        let mut stmt = self.store.conn().prepare(
            "SELECT m.id, m.source_id, s.display_name, m.external_id, m.thread_id,
                    m.sender, m.subject, m.body, m.sent_at, m.url, m.source_unread,
                    m.has_attachments, m.seen_at
             FROM messages m
             JOIN sources s ON s.id = m.source_id
             WHERE m.deleted_at IS NULL AND (?1 IS NULL OR m.source_id = ?1)
             ORDER BY m.sent_ms DESC, m.external_id
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![source_id, limit], |r| {
            let source_unread: bool = r.get(10)?;
            let seen_at: Option<i64> = r.get(12)?;
            Ok(MailMessage {
                id: r.get(0)?,
                source_id: r.get(1)?,
                source_name: r.get(2)?,
                external_id: r.get(3)?,
                thread_id: r.get(4)?,
                sender: r.get(5)?,
                subject: r.get(6)?,
                body: r.get(7)?,
                sent_at: r.get(8)?,
                url: r.get(9)?,
                unread: source_unread && seen_at.is_none(),
                has_attachments: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Messages from every source the owner has not hidden from apps, newest
    /// first. `source` matches a source id or display name; `None` means every
    /// such source. Notifications never appear here; the door's mail tool is
    /// the only caller.
    pub fn list_messages_visible(
        &self,
        source: Option<&str>,
        unread_only: bool,
        limit: usize,
    ) -> Result<Vec<MailMessage>> {
        let limit = limit.clamp(1, MAX_MAIL_ITEMS) as i64;
        let mut stmt = self.store.conn().prepare(
            "SELECT m.id, m.source_id, s.display_name, m.external_id, m.thread_id,
                    m.sender, m.subject, m.body, m.sent_at, m.url, m.source_unread,
                    m.has_attachments, m.seen_at
             FROM messages m
             JOIN sources s ON s.id = m.source_id
             WHERE m.deleted_at IS NULL AND s.deleted_at IS NULL
               AND s.hidden_from_apps = 0
               AND (?1 IS NULL OR m.source_id = ?1
                    OR s.display_name = ?1 COLLATE NOCASE)
               AND (?2 = 0 OR (m.source_unread = 1 AND m.seen_at IS NULL))
             ORDER BY m.sent_ms DESC, m.external_id
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![source, unread_only as i64, limit], |r| {
            let source_unread: bool = r.get(10)?;
            let seen_at: Option<i64> = r.get(12)?;
            Ok(MailMessage {
                id: r.get(0)?,
                source_id: r.get(1)?,
                source_name: r.get(2)?,
                external_id: r.get(3)?,
                thread_id: r.get(4)?,
                sender: r.get(5)?,
                subject: r.get(6)?,
                body: r.get(7)?,
                sent_at: r.get(8)?,
                url: r.get(9)?,
                unread: source_unread && seen_at.is_none(),
                has_attachments: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn mark_notification_seen(&mut self, id: &str) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE notifications SET seen_at = COALESCE(seen_at, ?2), updated_at = ?2,
                    hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("notification does not exist".into()));
        }
        Ok(())
    }

    pub fn mark_message_seen(&mut self, id: &str) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE messages SET seen_at = COALESCE(seen_at, ?2), updated_at = ?2,
                    hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput("message does not exist".into()));
        }
        Ok(())
    }

    pub fn mark_all_mail_seen(&mut self) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "UPDATE notifications SET seen_at = ?1, updated_at = ?1, hlc = ?2, device_id = ?3
             WHERE seen_at IS NULL AND deleted_at IS NULL",
            params![now, hlc, device],
        )?;
        tx.execute(
            "UPDATE messages SET seen_at = ?1, updated_at = ?1, hlc = ?2, device_id = ?3
             WHERE seen_at IS NULL AND deleted_at IS NULL",
            params![now, hlc, device],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn mail_status(&self, source_id: &str) -> Result<MailStatus> {
        let state = self
            .store
            .conn()
            .query_row(
                "SELECT status, status_message, last_sync_at, last_ok_at
                 FROM source_sync_state WHERE source_id = ?1 AND channel = ?2",
                params![source_id, MAIL_CHANNEL],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                    ))
                },
            )
            .optional()?;
        let unread_notifications = self.store.conn().query_row(
            "SELECT count(*) FROM notifications
             WHERE source_id = ?1 AND deleted_at IS NULL AND seen_at IS NULL",
            [source_id],
            |r| r.get(0),
        )?;
        let unread_messages = self.store.conn().query_row(
            "SELECT count(*) FROM messages
             WHERE source_id = ?1 AND deleted_at IS NULL AND seen_at IS NULL
               AND source_unread = 1",
            [source_id],
            |r| r.get(0),
        )?;
        let (status, status_message, last_sync_at, last_ok_at) =
            state.unwrap_or_else(|| (MAIL_IDLE.to_owned(), None, None, None));
        Ok(MailStatus {
            status,
            status_message,
            last_sync_at,
            last_ok_at,
            unread_notifications,
            unread_messages,
        })
    }

    /// Every unread notification and unread message, across all sources.
    pub fn mail_unread_total(&self) -> Result<i64> {
        let notifications: i64 = self.store.conn().query_row(
            "SELECT count(*) FROM notifications
             WHERE deleted_at IS NULL AND seen_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let messages: i64 = self.store.conn().query_row(
            "SELECT count(*) FROM messages
             WHERE deleted_at IS NULL AND seen_at IS NULL AND source_unread = 1",
            [],
            |r| r.get(0),
        )?;
        Ok(notifications + messages)
    }

    /// One status for the combined Mail view: the worst source state wins.
    pub fn mail_status_all(&self) -> Result<MailStatus> {
        let mut stmt = self.store.conn().prepare(
            "SELECT status, status_message, last_sync_at, last_ok_at
             FROM source_sync_state WHERE channel = ?1",
        )?;
        let states = stmt
            .query_map([MAIL_CHANNEL], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut status = MAIL_IDLE.to_owned();
        let mut status_message = None;
        let mut last_sync_at = None;
        let mut last_ok_at = None;
        for (next_status, next_message, next_sync, next_ok) in states {
            if status_rank(&next_status) > status_rank(&status) {
                status = next_status;
                status_message = next_message;
            } else if status == next_status && status_message.is_none() {
                status_message = next_message;
            }
            last_sync_at = last_sync_at.max(next_sync);
            last_ok_at = last_ok_at.max(next_ok);
        }

        let unread_notifications = self.store.conn().query_row(
            "SELECT count(*) FROM notifications
             WHERE deleted_at IS NULL AND seen_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let unread_messages = self.store.conn().query_row(
            "SELECT count(*) FROM messages
             WHERE deleted_at IS NULL AND seen_at IS NULL AND source_unread = 1",
            [],
            |r| r.get(0),
        )?;
        Ok(MailStatus {
            status,
            status_message,
            last_sync_at,
            last_ok_at,
            unread_notifications,
            unread_messages,
        })
    }

    pub fn set_mail_status(
        &mut self,
        source_id: &str,
        status: &str,
        message: Option<&str>,
    ) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let message = message.map(truncate_message);
        self.store.conn().execute(
            "INSERT INTO source_sync_state
                 (source_id, channel, status, status_message, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(source_id, channel) DO UPDATE SET
                 status = excluded.status,
                 status_message = excluded.status_message,
                 updated_at = excluded.updated_at,
                 hlc = excluded.hlc,
                 device_id = excluded.device_id",
            params![
                source_id,
                MAIL_CHANNEL,
                status,
                message,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(())
    }

    pub fn record_mail_sync(
        &mut self,
        source_id: &str,
        ok: bool,
        message: Option<&str>,
    ) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let message = message.map(truncate_message);
        self.store.conn().execute(
            "INSERT INTO source_sync_state
                 (source_id, channel, status, status_message, last_sync_at, last_ok_at,
                  updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?7, ?8)
             ON CONFLICT(source_id, channel) DO UPDATE SET
                 status = excluded.status,
                 status_message = excluded.status_message,
                 last_sync_at = excluded.last_sync_at,
                 last_ok_at = COALESCE(excluded.last_ok_at, source_sync_state.last_ok_at),
                 updated_at = excluded.updated_at,
                 hlc = excluded.hlc,
                 device_id = excluded.device_id",
            params![
                source_id,
                MAIL_CHANNEL,
                if ok { MAIL_READY } else { MAIL_ERROR },
                message,
                now,
                if ok { Some(now) } else { None },
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(())
    }
}

fn status_rank(status: &str) -> u8 {
    match status {
        MAIL_NEEDS_AUTH => 4,
        MAIL_ERROR => 3,
        MAIL_SYNCING => 2,
        MAIL_READY => 1,
        _ => 0,
    }
}

fn truncate_message(message: &str) -> String {
    const MAX: usize = 300;
    let trimmed = message.trim();
    if trimmed.chars().count() <= MAX {
        return trimmed.to_owned();
    }
    trimmed.chars().take(MAX).collect()
}

fn parse_instant(text: &str) -> Result<i64> {
    DateTime::parse_from_rfc3339(text.trim())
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

    fn notification(id: &str, posted_at: &str) -> ConnectorNotification {
        ConnectorNotification {
            external_id: id.to_owned(),
            title: format!("Note {id}"),
            body: Some("Body".to_owned()),
            url: None,
            posted_at: posted_at.to_owned(),
        }
    }

    fn message(id: &str, sent_at: &str, unread: bool) -> ConnectorMessage {
        ConnectorMessage {
            external_id: id.to_owned(),
            thread_id: Some(id.to_owned()),
            sender: Some("Teacher".to_owned()),
            subject: Some(format!("Subject {id}")),
            body: Some("Body".to_owned()),
            sent_at: sent_at.to_owned(),
            url: None,
            unread,
            has_attachments: false,
        }
    }

    #[test]
    fn upserts_lists_and_marks_mail_items() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();

        ws.upsert_notifications(
            &source.id,
            &[
                notification("n1", "2026-11-10T07:51:00+01:00"),
                notification("n2", "2026-11-09T06:37:00+01:00"),
            ],
        )
        .unwrap();
        ws.upsert_messages(
            &source.id,
            &[
                message("m1", "2026-11-13T14:03:00+01:00", true),
                message("m2", "2026-11-11T08:23:00+01:00", false),
            ],
        )
        .unwrap();

        let notifications = ws.list_notifications(&source.id, 10).unwrap();
        assert_eq!(notifications.len(), 2);
        assert_eq!(notifications[0].external_id, "n1");
        assert!(!notifications[0].seen);

        let messages = ws.list_messages(&source.id, 10).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].external_id, "m1");
        assert!(messages[0].unread);
        assert!(!messages[1].unread);

        let status = ws.mail_status(&source.id).unwrap();
        assert_eq!(status.unread_notifications, 2);
        assert_eq!(status.unread_messages, 1);

        ws.mark_notification_seen(&notifications[0].id).unwrap();
        ws.mark_message_seen(&messages[0].id).unwrap();
        let status = ws.mail_status(&source.id).unwrap();
        assert_eq!(status.unread_notifications, 1);
        assert_eq!(status.unread_messages, 0);

        // A later sync updates content but keeps the local seen mark.
        ws.upsert_notifications(
            &source.id,
            &[notification("n1", "2026-11-10T07:51:00+01:00")],
        )
        .unwrap();
        let notifications = ws.list_notifications(&source.id, 10).unwrap();
        assert_eq!(notifications[0].external_id, "n1");
        assert!(notifications[0].seen);

        ws.record_mail_sync(&source.id, true, None).unwrap();
        let status = ws.mail_status(&source.id).unwrap();
        assert_eq!(status.status, MAIL_READY);
        assert!(status.last_ok_at.is_some());
        ws.record_mail_sync(&source.id, false, Some("offline"))
            .unwrap();
        let status = ws.mail_status(&source.id).unwrap();
        assert_eq!(status.status, MAIL_ERROR);
        assert_eq!(status.status_message.as_deref(), Some("offline"));
        assert!(status.last_ok_at.is_some());
    }

    #[test]
    fn message_activity_reports_only_new_or_newer_unread_threads() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws.ensure_source("gmail", "google", "Gmail").unwrap();

        let first = [message("t1", "2026-11-13T14:03:00+01:00", true)];
        assert_eq!(
            ws.message_activity(&source.id, &first).unwrap(),
            MessageActivity {
                new_unread: 1,
                updated_unread: 0
            }
        );
        ws.upsert_messages(&source.id, &first).unwrap();

        // The same thread at the same time is not a new notification.
        assert_eq!(
            ws.message_activity(&source.id, &first).unwrap(),
            MessageActivity::default()
        );

        // A reply moves sent_ms forward while the thread stays unread.
        let replied = [message("t1", "2026-11-13T15:03:00+01:00", true)];
        assert_eq!(
            ws.message_activity(&source.id, &replied).unwrap(),
            MessageActivity {
                new_unread: 0,
                updated_unread: 1
            }
        );

        // Read threads and already-current threads do not notify.
        let read = [message("t2", "2026-11-14T09:00:00+01:00", false)];
        assert_eq!(
            ws.message_activity(&source.id, &read).unwrap(),
            MessageActivity::default()
        );
        ws.upsert_messages(&source.id, &read).unwrap();
        assert_eq!(
            ws.message_activity(&source.id, &read).unwrap(),
            MessageActivity::default()
        );
    }

    #[test]
    fn lists_every_source_with_names_and_totals_unread() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let vklass = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        let gmail = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        ws.upsert_notifications(
            &vklass.id,
            &[notification("n1", "2026-11-10T07:51:00+01:00")],
        )
        .unwrap();
        ws.upsert_messages(
            &gmail.id,
            &[
                message("g1", "2026-11-13T14:03:00+01:00", true),
                message("g2", "2026-11-12T08:00:00+01:00", false),
            ],
        )
        .unwrap();
        ws.set_mail_status(&vklass.id, MAIL_READY, None).unwrap();
        ws.set_mail_status(&gmail.id, MAIL_SYNCING, None).unwrap();

        let messages = ws.list_messages_for(None, 10).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].source_id, "gmail");
        assert_eq!(messages[0].source_name, "Gmail");

        let notifications = ws.list_notifications_for(None, 10).unwrap();
        assert_eq!(notifications[0].source_name, "Vklass");

        assert_eq!(ws.mail_unread_total().unwrap(), 2);
        let all = ws.mail_status_all().unwrap();
        assert_eq!(all.status, MAIL_SYNCING);
        assert_eq!(all.unread_notifications, 1);
        assert_eq!(all.unread_messages, 1);
    }

    #[test]
    fn mark_all_seen_clears_both_badges() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let source = ws
            .ensure_source(crate::connectors::VKLASS_SOURCE_ID, "vklass", "Vklass")
            .unwrap();
        ws.upsert_notifications(
            &source.id,
            &[notification("n1", "2026-11-10T07:51:00+01:00")],
        )
        .unwrap();
        ws.upsert_messages(
            &source.id,
            &[message("m1", "2026-11-13T14:03:00+01:00", true)],
        )
        .unwrap();
        ws.mark_all_mail_seen().unwrap();
        let status = ws.mail_status(&source.id).unwrap();
        assert_eq!(status.unread_notifications, 0);
        assert_eq!(status.unread_messages, 0);
    }

    #[test]
    fn the_visible_feed_skips_hidden_sources_and_notifications() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let school = ws.ensure_source("vklass", "vklass", "Vklass").unwrap();
        let gmail = ws.ensure_source("gmail", "google", "Gmail").unwrap();
        ws.upsert_notifications(
            &school.id,
            &[notification("n1", "2026-11-10T07:51:00+01:00")],
        )
        .unwrap();
        ws.upsert_messages(
            &school.id,
            &[
                message("s1", "2026-11-11T09:00:00+01:00", true),
                message("s2", "2026-11-10T09:00:00+01:00", false),
            ],
        )
        .unwrap();
        ws.upsert_messages(
            &gmail.id,
            &[
                message("g1", "2026-11-13T14:03:00+01:00", true),
                message("g2", "2026-11-12T08:00:00+01:00", false),
            ],
        )
        .unwrap();

        let all = ws.list_messages_visible(None, false, 10).unwrap();
        assert_eq!(all.len(), 4, "notifications are never messages");
        assert_eq!(all[0].external_id, "g1", "newest first");

        let by_id = ws.list_messages_visible(Some("gmail"), false, 10).unwrap();
        assert_eq!(by_id.len(), 2);
        let by_name = ws.list_messages_visible(Some("Gmail"), false, 10).unwrap();
        assert_eq!(by_name.len(), 2, "a display name works too");

        let unread = ws.list_messages_visible(None, true, 10).unwrap();
        assert_eq!(unread.len(), 2);
        assert!(unread.iter().all(|message| message.unread));

        assert_eq!(ws.list_messages_visible(None, false, 1).unwrap().len(), 1);

        ws.set_source_hidden("gmail", true).unwrap();
        let all = ws.list_messages_visible(None, false, 10).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|message| message.source_name == "Vklass"));
        // Naming the hidden source finds nothing either.
        assert!(ws
            .list_messages_visible(Some("gmail"), false, 10)
            .unwrap()
            .is_empty());
    }
}
