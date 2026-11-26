//! The parts of the connector contract Horus currently consumes.

use serde::Deserialize;

/// One event as a connector reports it (CONTRACT.md, list_events).
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectorEvent {
    pub external_id: String,
    pub title: String,
    #[serde(default)]
    pub all_day: bool,
    pub start: String,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

fn default_kind() -> String {
    "other".to_owned()
}

/// The window a list_events answer claims to be complete for.
#[derive(Debug, Clone, Deserialize)]
pub struct CoveredWindow {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListEventsOutput {
    pub events: Vec<ConnectorEvent>,
    pub covered: CoveredWindow,
    /// `partial` marks a degraded answer; Horus keeps its stored events and
    /// skips change detection. Anything else (or absent) is complete.
    #[serde(default)]
    pub status: Option<String>,
    /// Counts this source's answers in order; a gap means one was missed.
    #[serde(default)]
    pub sequence: Option<u64>,
}

/// One notification as a connector reports it (CONTRACT.md, list_notifications).
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectorNotification {
    pub external_id: String,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    pub posted_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListNotificationsOutput {
    pub notifications: Vec<ConnectorNotification>,
}

/// One message thread as a connector reports it (CONTRACT.md, list_messages).
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectorMessage {
    pub external_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub sender: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    pub sent_at: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub has_attachments: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListMessagesOutput {
    pub messages: Vec<ConnectorMessage>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectorStatus {
    pub configured: bool,
    pub has_session: bool,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SyncReport {
    pub events: usize,
    pub covered: CoveredWindow,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthCheck {
    pub ok: bool,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectorDescription {
    pub contract_version: u32,
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub notifications: bool,
    #[serde(default)]
    pub messages: bool,
}
