//! Keys: passwords, API keys and secure notes.
//!
//! This is the whole data layer for the one section of Horus that the door can
//! never reach (see `docs/decisions/0005-keys.md`). Secrets live in the
//! encrypted vault and are returned only by [`Workspace::key_secret`]; every
//! list, search and detail type is a [`KeySummary`], which has no secret field.

mod breach;
mod clipboard;
mod generator;
mod secret;
mod words;

pub use breach::{check_secret, BreachClient, BreachError, BreachResult, UreqBreachClient};
pub use clipboard::{Clipboard, ClipboardError, ClipboardGuard, CLIPBOARD_CLEAR_MS};
pub use generator::{generate_passphrase, generate_password, PassphraseOptions, PasswordOptions};
pub use secret::Secret;

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{parse_uuid, Workspace};
use crate::{Error, Result};

pub const MAX_KEY_NAME_CHARS: usize = 200;
pub const MAX_KEY_FIELD_CHARS: usize = 2048;
pub const MAX_KEY_NOTES_CHARS: usize = 20_000;
pub const MAX_SECRET_CHARS: usize = 100_000;
pub const MAX_KEY_SEARCH_RESULTS: usize = 30;

/// The three kinds of key. Each has its own fields in the form and the detail
/// view; storage is one table because the shape is otherwise the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Password,
    ApiKey,
    Note,
}

impl KeyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            KeyKind::Password => "password",
            KeyKind::ApiKey => "api_key",
            KeyKind::Note => "note",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "password" => Ok(KeyKind::Password),
            "api_key" => Ok(KeyKind::ApiKey),
            "note" => Ok(KeyKind::Note),
            _ => Err(Error::InvalidInput("that is not a kind of key".into())),
        }
    }
}

/// A key without its secret, which is all the list, the detail view and the
/// search ever return.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeySummary {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub username: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    /// The future "used by <source>" marker (slice 3.5).
    pub used_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    /// The last breach answer for this key, if it was ever checked.
    pub breach_count: Option<i64>,
    pub breach_checked_at: Option<i64>,
}

/// Everything needed to create a key. The secret is required.
#[derive(Debug)]
pub struct KeyInput {
    pub name: String,
    pub kind: KeyKind,
    pub username: Option<String>,
    pub url: Option<String>,
    pub secret: Secret,
    pub notes: Option<String>,
    pub used_by: Option<String>,
}

/// An edit. A missing secret keeps the stored one, because the form never
/// receives the secret to send it back.
#[derive(Debug)]
pub struct KeyUpdate {
    pub name: String,
    pub kind: KeyKind,
    pub username: Option<String>,
    pub url: Option<String>,
    pub secret: Option<Secret>,
    pub notes: Option<String>,
    pub used_by: Option<String>,
}

const KEY_COLUMNS: &str = "id, name, kind, username, url, notes, used_by, created_at, \
     updated_at, deleted_at, breach_count, breach_checked_at";

fn summary_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<KeySummary> {
    let id: String = r.get(0)?;
    Ok(KeySummary {
        id: parse_uuid(0, &id)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        username: r.get(3)?,
        url: r.get(4)?,
        notes: r.get(5)?,
        used_by: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
        deleted_at: r.get(9)?,
        breach_count: r.get(10)?,
        breach_checked_at: r.get(11)?,
    })
}

/// A trimmed, required line of text. Control characters (including a newline)
/// are refused: these fields are labels, not prose.
fn clean_required(value: &str, what: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::InvalidInput(format!("a key needs a {what}")));
    }
    if value.chars().count() > max {
        return Err(Error::InvalidInput(format!(
            "the {what} is longer than {max} characters"
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(Error::InvalidInput(format!(
            "the {what} contains a control character"
        )));
    }
    Ok(value.to_owned())
}

fn clean_optional(value: Option<&str>, what: &str, max: usize) -> Result<Option<String>> {
    match value.map(str::trim).filter(|text| !text.is_empty()) {
        None => Ok(None),
        Some(text) => clean_required(text, what, max).map(Some),
    }
}

/// Notes may hold paragraphs; other control characters are still refused.
fn clean_notes(value: Option<&str>) -> Result<Option<String>> {
    let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > MAX_KEY_NOTES_CHARS {
        return Err(Error::InvalidInput(format!(
            "the notes are longer than {MAX_KEY_NOTES_CHARS} characters"
        )));
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(Error::InvalidInput(
            "the notes contain a control character".into(),
        ));
    }
    Ok(Some(text.to_owned()))
}

fn clean_secret(secret: &Secret) -> Result<()> {
    if secret.is_empty() {
        return Err(Error::InvalidInput("the secret is empty".into()));
    }
    if secret.char_count() > MAX_SECRET_CHARS {
        return Err(Error::InvalidInput(format!(
            "the secret is longer than {MAX_SECRET_CHARS} characters"
        )));
    }
    if secret.expose().contains('\0') {
        return Err(Error::InvalidInput(
            "the secret contains a null character".into(),
        ));
    }
    Ok(())
}

struct ValidInput {
    name: String,
    username: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    used_by: Option<String>,
}

fn validate(
    name: &str,
    username: Option<&str>,
    url: Option<&str>,
    notes: Option<&str>,
    used_by: Option<&str>,
) -> Result<ValidInput> {
    Ok(ValidInput {
        name: clean_required(name, "name", MAX_KEY_NAME_CHARS)?,
        username: clean_optional(username, "username", MAX_KEY_FIELD_CHARS)?,
        url: clean_optional(url, "url or service", MAX_KEY_FIELD_CHARS)?,
        notes: clean_notes(notes)?,
        used_by: clean_optional(used_by, "source label", MAX_KEY_NAME_CHARS)?,
    })
}

impl Workspace {
    /// Add a key. The secret is required and is never echoed back.
    pub fn create_key(&mut self, input: KeyInput) -> Result<KeySummary> {
        clean_secret(&input.secret)?;
        let valid = validate(
            &input.name,
            input.username.as_deref(),
            input.url.as_deref(),
            input.notes.as_deref(),
            input.used_by.as_deref(),
        )?;
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let kind = input.kind.as_str();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO keys
             (id, name, kind, username, url, secret, notes, used_by,
              created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11)",
            params![
                id.to_string(),
                valid.name,
                kind,
                valid.username,
                valid.url,
                input.secret.expose(),
                valid.notes,
                valid.used_by,
                now,
                hlc,
                device
            ],
        )?;
        tx.commit()?;
        Ok(KeySummary {
            id,
            name: valid.name,
            kind: kind.to_owned(),
            username: valid.username,
            url: valid.url,
            notes: valid.notes,
            used_by: valid.used_by,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            breach_count: None,
            breach_checked_at: None,
        })
    }

    /// Change a key's fields. `secret: None` keeps the stored secret.
    pub fn update_key(&mut self, id: Uuid, update: KeyUpdate) -> Result<KeySummary> {
        if let Some(secret) = &update.secret {
            clean_secret(secret)?;
        }
        let valid = validate(
            &update.name,
            update.username.as_deref(),
            update.url.as_deref(),
            update.notes.as_deref(),
            update.used_by.as_deref(),
        )?;
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let kind = update.kind.as_str();
        let secret = update.secret.as_ref().map(Secret::expose);
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE keys
             SET name = ?2, kind = ?3, username = ?4, url = ?5,
                 secret = COALESCE(?6, secret), notes = ?7, used_by = ?8,
                 updated_at = ?9, hlc = ?10, device_id = ?11
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                valid.name,
                kind,
                valid.username,
                valid.url,
                secret,
                valid.notes,
                valid.used_by,
                now,
                hlc,
                device
            ],
        )?;
        if changed == 0 {
            return Err(Error::KeyNotFound(id));
        }
        tx.commit()?;
        self.get_key(id)
    }

    /// Live keys, by name.
    pub fn list_keys(&self) -> Result<Vec<KeySummary>> {
        self.query_keys("deleted_at IS NULL ORDER BY name COLLATE NOCASE, id")
    }

    /// Keys in the trash, most recently deleted first.
    pub fn list_key_trash(&self) -> Result<Vec<KeySummary>> {
        self.query_keys("deleted_at IS NOT NULL ORDER BY deleted_at DESC, id")
    }

    fn query_keys(&self, filter: &str) -> Result<Vec<KeySummary>> {
        let mut stmt = self
            .store
            .conn()
            .prepare(&format!("SELECT {KEY_COLUMNS} FROM keys WHERE {filter}"))?;
        let rows = stmt.query_map([], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_key(&self, id: Uuid) -> Result<KeySummary> {
        self.store
            .conn()
            .query_row(
                &format!("SELECT {KEY_COLUMNS} FROM keys WHERE id = ?1 AND deleted_at IS NULL"),
                [id.to_string()],
                summary_from_row,
            )
            .optional()?
            .ok_or(Error::KeyNotFound(id))
    }

    /// The one read that returns a secret. Nothing else in this module selects
    /// the `secret` column.
    pub fn key_secret(&self, id: Uuid) -> Result<Secret> {
        let secret: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT secret FROM keys WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        secret.map(Secret::new).ok_or(Error::KeyNotFound(id))
    }

    /// Keys matching `query` in name, username, url, kind or `used_by`.
    ///
    /// Never the secret, and never the notes: a secure note's body lives in
    /// the secret column, and ordinary notes may hold the same sensitive text
    /// as the secret. This is a separate query from the Life index.
    pub fn search_keys(&self, query: &str) -> Result<Vec<KeySummary>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {KEY_COLUMNS} FROM keys WHERE deleted_at IS NULL
               AND (instr(lower(name), lower(?1)) > 0
                 OR instr(lower(COALESCE(username, '')), lower(?1)) > 0
                 OR instr(lower(COALESCE(url, '')), lower(?1)) > 0
                 OR instr(lower(REPLACE(kind, '_', ' ')), lower(?1)) > 0
                 OR instr(lower(COALESCE(used_by, '')), lower(?1)) > 0)
             ORDER BY name COLLATE NOCASE, id LIMIT ?2"
        ))?;
        let rows = stmt.query_map(
            params![query, MAX_KEY_SEARCH_RESULTS as i64],
            summary_from_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Move a key to the trash; it can be restored for 30 days.
    pub fn trash_key(&mut self, id: Uuid) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE keys SET deleted_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::KeyNotFound(id));
        }
        Ok(())
    }

    pub fn restore_key(&mut self, id: Uuid) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE keys SET deleted_at = NULL, updated_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NOT NULL",
            params![id.to_string(), now, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::KeyNotFound(id));
        }
        Ok(())
    }

    /// Remove a trashed key for good. SQLCipher's `secure_delete` overwrites
    /// the freed pages; no tombstone is kept.
    pub fn purge_key(&mut self, id: Uuid) -> Result<()> {
        let changed = self.store.conn_mut().execute(
            "DELETE FROM keys WHERE id = ?1 AND deleted_at IS NOT NULL",
            [id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::KeyNotFound(id));
        }
        Ok(())
    }

    /// Purge everything older than the trash retention. Called when the vault
    /// opens, like the page trash.
    pub(super) fn purge_expired_key_trash(&mut self, now: i64) -> Result<()> {
        self.store.conn_mut().execute(
            "DELETE FROM keys WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
            [now - super::TRASH_RETENTION_MS],
        )?;
        Ok(())
    }

    /// Remember a breach-check answer. A count and a time only.
    pub fn record_breach(&mut self, id: Uuid, result: BreachResult) -> Result<KeySummary> {
        let (_, hlc) = self.clock.tick();
        let changed = self.store.conn_mut().execute(
            "UPDATE keys SET breach_count = ?2, breach_checked_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id.to_string(),
                i64::from(result.count),
                result.checked_at,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::KeyNotFound(id));
        }
        self.get_key(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::semantic;
    use crate::vault::KdfParams;
    use breach::BreachClient;
    use secrecy::SecretString;
    use std::collections::BTreeSet;
    use std::path::Path;

    const PASS: &str = "correct horse battery";

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from(PASS.to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    fn input(name: &str, kind: KeyKind, secret: &str) -> KeyInput {
        KeyInput {
            name: name.to_owned(),
            kind,
            username: None,
            url: None,
            secret: Secret::new(secret),
            notes: None,
            used_by: None,
        }
    }

    #[test]
    fn kinds_round_trip_and_input_is_validated() {
        for kind in [KeyKind::Password, KeyKind::ApiKey, KeyKind::Note] {
            assert_eq!(KeyKind::parse(kind.as_str()).unwrap(), kind);
        }
        assert!(KeyKind::parse("passphrase").is_err());

        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let password = input("School Wi-Fi", KeyKind::Password, "wifi-password");
        let saved = ws.create_key(password).unwrap();
        assert_eq!(saved.kind, "password");

        let api = ws
            .create_key(KeyInput {
                username: Some("  account  ".to_owned()),
                url: Some("https://api.example.com".to_owned()),
                notes: Some("Rotate at the end of term.\nSecond line.".to_owned()),
                used_by: Some("Calendar".to_owned()),
                ..input("OpenAI", KeyKind::ApiKey, "sk-test")
            })
            .unwrap();
        assert_eq!(api.username.as_deref(), Some("account"));

        let note = ws
            .create_key(input("Door code", KeyKind::Note, "line one\nline two"))
            .unwrap();
        assert_eq!(note.kind, "note");

        // A name and a secret are required; overlong and strange text is not.
        let mut missing_name = input("   ", KeyKind::Password, "x");
        missing_name.name = "   ".to_owned();
        assert!(matches!(
            ws.create_key(missing_name),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.create_key(input("empty", KeyKind::Password, "")),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.create_key(input(
                &"n".repeat(MAX_KEY_NAME_CHARS + 1),
                KeyKind::Password,
                "x"
            )),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.create_key(input("bad\nname", KeyKind::Password, "x")),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.create_key(input("nul", KeyKind::Password, "a\0b")),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn list_detail_and_search_never_carry_the_secret() {
        const SECRET: &str = "SecretMarker-4c19-never-in-a-list";
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let key = ws
            .create_key(KeyInput {
                notes: Some("A note beside it".to_owned()),
                ..input("Wi-Fi", KeyKind::Password, SECRET)
            })
            .unwrap();

        let listed = serde_json::to_string(&ws.list_keys().unwrap()).unwrap();
        let detail = serde_json::to_string(&ws.get_key(key.id).unwrap()).unwrap();
        let found = serde_json::to_string(&ws.search_keys("Wi-Fi").unwrap()).unwrap();
        for text in [listed, detail, found] {
            assert!(!text.contains(SECRET), "a summary leaked the secret");
        }

        // The one way out is the reveal read.
        assert_eq!(ws.key_secret(key.id).unwrap().expose(), SECRET);
        assert_eq!(
            format!("{:?}", ws.key_secret(key.id).unwrap()),
            "Secret(***)"
        );
    }

    #[test]
    fn search_uses_labels_but_never_the_secret_or_notes() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let key = ws
            .create_key(KeyInput {
                username: Some("owner@example.com".to_owned()),
                url: Some("https://api.openai.com/v1".to_owned()),
                notes: Some("NotesMarker-77ab rotate after use".to_owned()),
                used_by: Some("Calendar".to_owned()),
                ..input("OpenAI", KeyKind::ApiKey, "SecretMarker-11cd")
            })
            .unwrap();

        for query in ["openai", "owner", "api.openai", "api key", "calendar"] {
            let hits = ws.search_keys(query).unwrap();
            assert_eq!(hits.len(), 1, "query {query:?} should find the key");
            assert_eq!(hits[0].id, key.id);
        }
        for query in ["SecretMarker", "NotesMarker", "rotate"] {
            assert!(
                ws.search_keys(query).unwrap().is_empty(),
                "query {query:?} must not match the secret or notes"
            );
        }
        // A trashed key disappears from search too.
        ws.trash_key(key.id).unwrap();
        assert!(ws.search_keys("openai").unwrap().is_empty());
    }

    #[test]
    fn update_keeps_the_secret_when_the_form_sent_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let key = ws
            .create_key(input("Key", KeyKind::Password, "first-secret"))
            .unwrap();

        ws.update_key(
            key.id,
            KeyUpdate {
                name: "Renamed".to_owned(),
                kind: KeyKind::Password,
                username: Some("me".to_owned()),
                url: None,
                secret: None,
                notes: None,
                used_by: None,
            },
        )
        .unwrap();
        assert_eq!(ws.get_key(key.id).unwrap().name, "Renamed");
        assert_eq!(ws.key_secret(key.id).unwrap().expose(), "first-secret");

        ws.update_key(
            key.id,
            KeyUpdate {
                name: "Renamed".to_owned(),
                kind: KeyKind::ApiKey,
                username: None,
                url: Some("https://example.com".to_owned()),
                secret: Some(Secret::new("second-secret")),
                notes: None,
                used_by: None,
            },
        )
        .unwrap();
        assert_eq!(ws.key_secret(key.id).unwrap().expose(), "second-secret");
        assert_eq!(ws.get_key(key.id).unwrap().kind, "api_key");
    }

    #[test]
    fn trash_restore_and_purge_work_like_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let key = ws
            .create_key(input("Key", KeyKind::Password, "secret"))
            .unwrap();

        ws.trash_key(key.id).unwrap();
        assert!(ws.list_keys().unwrap().is_empty());
        assert_eq!(ws.list_key_trash().unwrap()[0].id, key.id);
        // A trashed key cannot be opened or revealed.
        assert!(matches!(ws.get_key(key.id), Err(Error::KeyNotFound(_))));
        assert!(matches!(ws.key_secret(key.id), Err(Error::KeyNotFound(_))));

        ws.restore_key(key.id).unwrap();
        assert_eq!(ws.list_keys().unwrap()[0].id, key.id);
        assert!(ws.list_key_trash().unwrap().is_empty());

        // Purge needs it in the trash first.
        assert!(matches!(ws.purge_key(key.id), Err(Error::KeyNotFound(_))));
        ws.trash_key(key.id).unwrap();
        ws.purge_key(key.id).unwrap();
        assert!(ws.list_key_trash().unwrap().is_empty());
        let rows: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn old_key_trash_is_purged_when_the_vault_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let old = ws
            .create_key(input("Old", KeyKind::Password, "old-secret"))
            .unwrap();
        let recent = ws
            .create_key(input("Recent", KeyKind::Password, "recent-secret"))
            .unwrap();
        ws.trash_key(old.id).unwrap();
        ws.trash_key(recent.id).unwrap();
        ws.store()
            .conn()
            .execute(
                "UPDATE keys SET deleted_at = deleted_at - ?2 WHERE id = ?1",
                params![
                    old.id.to_string(),
                    crate::domain::TRASH_RETENTION_MS + 1_000
                ],
            )
            .unwrap();
        drop(ws);

        let ws = Workspace::open(
            crate::vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap(),
        )
        .unwrap();
        let trash = ws.list_key_trash().unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, recent.id);
    }

    /// A client that answers a fixed count for any prefix and remembers what
    /// it was asked.
    struct FakeBreach {
        count: u32,
        asked: std::cell::RefCell<Vec<String>>,
    }

    impl BreachClient for FakeBreach {
        fn range(&self, prefix: &str) -> std::result::Result<Vec<(String, u32)>, BreachError> {
            self.asked.borrow_mut().push(prefix.to_owned());
            // The real suffix for "password", so the matching path runs.
            Ok(vec![(
                "1E4C9B93F3F0682250B6CF8331B7EE68FD8".to_owned(),
                self.count,
            )])
        }
    }

    #[test]
    fn a_breach_check_stores_the_count_and_sends_only_the_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let key = ws
            .create_key(input("Mail", KeyKind::Password, "password"))
            .unwrap();
        let client = FakeBreach {
            count: 95_217,
            asked: std::cell::RefCell::new(Vec::new()),
        };

        let secret = ws.key_secret(key.id).unwrap();
        let result = check_secret(&client, &secret, 1_700_000_000_000).unwrap();
        assert_eq!(result.count, 95_217);
        let prefix = client.asked.borrow()[0].clone();
        assert_eq!(prefix, "5BAA6");
        assert!(!prefix.contains("password"));

        let updated = ws.record_breach(key.id, result).unwrap();
        assert_eq!(updated.breach_count, Some(95_217));
        assert_eq!(updated.breach_checked_at, Some(1_700_000_000_000));
        // The stored summary carries the count, not the secret or its hash.
        let text = serde_json::to_string(&updated).unwrap();
        assert!(!text.contains("1E4C9"));
        assert!(!text.contains("5BAA6"));
    }

    fn dir_text(dir: &Path) -> String {
        let mut text = String::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(path) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.filter_map(|entry| entry.ok()) {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Ok(bytes) = std::fs::read(&path) {
                    text.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
        }
        text
    }

    #[test]
    fn keys_reach_no_index_the_change_feed_or_the_markdown_export() {
        const MARKER: &str = "VaultMarker-6be2-only-in-keys";
        let dir = tempfile::tempdir().unwrap();
        let export = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        ws.set_embedder(Box::new(semantic::FakeEmbedder::new()));
        // One ordinary page, so the export and the indexes exist.
        let page = ws.create_page("A normal page", None, None).unwrap();
        {
            use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};
            let doc = Doc::new();
            let fragment = doc.get_or_insert_xml_fragment("default");
            {
                let mut txn = doc.transact_mut();
                let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                paragraph.push_back(&mut txn, XmlTextPrelim::new("ordinary words"));
            }
            let update = doc
                .transact()
                .encode_state_as_update_v1(&yrs::StateVector::default());
            ws.append_update(page.id, &update).unwrap();
        }

        let key = ws
            .create_key(KeyInput {
                username: Some(MARKER.to_owned()),
                url: Some(format!("https://{}.example", MARKER.to_lowercase())),
                notes: Some(MARKER.to_owned()),
                used_by: Some(MARKER.to_owned()),
                ..input(MARKER, KeyKind::Password, MARKER)
            })
            .unwrap();

        // Full-text search: the Life index only has pages.
        ws.refresh_index().unwrap();
        assert!(ws.search(MARKER).unwrap().is_empty());
        let fts_rows: i64 = ws
            .store()
            .conn()
            .query_row(
                "SELECT count(*) FROM page_fts WHERE page_fts MATCH ?1",
                [format!("\"{MARKER}\"*")],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fts_rows, 0);

        // Semantic index and search. The chunk text, which is what a hit shows,
        // never holds a key either.
        while ws.refresh_embeddings_batch().unwrap() == semantic::EMBED_BATCH {}
        assert!(ws
            .semantic_search(MARKER, 10, &|_| true)
            .unwrap()
            .iter()
            .all(|hit| !hit.snippet.contains(MARKER)));
        let chunk_rows: i64 = ws
            .store()
            .conn()
            .query_row(
                "SELECT count(*) FROM page_chunks WHERE instr(text, ?1) > 0",
                [MARKER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(chunk_rows, 0);

        // Change feed: keys are not pages and never appear in it.
        let changes = ws.changes_since(None, 500).unwrap();
        assert!(changes
            .changes
            .iter()
            .all(|change| change.page_id != key.id));
        let rendered: String = changes
            .changes
            .iter()
            .map(|change| format!("{} {:?} {}", change.page_id, change.kind, change.at))
            .collect();
        assert!(!rendered.contains(MARKER));

        // Markdown export, every page and collection CSV.
        ws.export_markdown(export.path(), None).unwrap();
        assert!(
            !dir_text(export.path()).contains(MARKER),
            "a Markdown export must never carry a key"
        );

        // The label search itself still finds the key.
        assert_eq!(ws.search_keys(MARKER).unwrap().len(), 1);

        // Backup listings are names, dates and sizes only.
        let backup = ws.backup(dir.path()).unwrap();
        assert!(!backup.name.contains(MARKER));
    }

    #[test]
    fn a_vault_backup_contains_keys() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let kept = ws
            .create_key(input("Before the backup", KeyKind::Password, "kept-secret"))
            .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        ws.create_key(input("After the backup", KeyKind::Password, "new-secret"))
            .unwrap();
        drop(ws);

        crate::domain::restore_backup(dir.path(), &backup.name).unwrap();
        let ws = Workspace::open(
            crate::vault::unlock(dir.path(), &SecretString::from(PASS.to_owned())).unwrap(),
        )
        .unwrap();
        let names: BTreeSet<String> = ws
            .list_keys()
            .unwrap()
            .into_iter()
            .map(|k| k.name)
            .collect();
        assert_eq!(names, BTreeSet::from(["Before the backup".to_owned()]));
        assert_eq!(ws.key_secret(kept.id).unwrap().expose(), "kept-secret");
    }

    #[test]
    fn the_vault_overwrites_freed_pages_because_secure_delete_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let ws = workspace(dir.path());
        let mode: i64 = ws
            .store()
            .conn()
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, 1, "delete forever relies on secure_delete");
    }
}
