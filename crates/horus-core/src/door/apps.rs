//! Paired apps: who may come through the door, with what token and scopes.
//!
//! The token is shown once, when the app is paired, and never stored: the
//! vault keeps the SHA-256 of it. A request presents the token, Horus hashes it,
//! looks the app up by that hash and compares the hashes in constant time.
//! Revoking sets `revoked_at`, and every request looks the app up again, so a
//! revoked token fails at once, including for a socket that is already open.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::error::{DoorError, DoorResult};
use super::scopes::AppScopes;
use crate::{Error, Result};

/// Tokens carry this prefix so they are recognisable in logs and bug reports.
pub const TOKEN_PREFIX: &str = "horus_";
const TOKEN_BYTES: usize = 32;
const HASH_LEN: usize = 32;
pub const MAX_APP_NAME_CHARS: usize = 80;

/// One paired app, as the Connected apps screen and the log show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct App {
    pub id: Uuid,
    pub name: String,
    /// The first characters of the token, so the owner can tell two apart.
    pub token_hint: String,
    pub scopes: AppScopes,
    /// Whether the owner let this app send what it reads to the cloud.
    pub cloud_allowed: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

impl App {
    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }
}

const APP_COLUMNS: &str =
    "id, name, token_hint, scopes, cloud_allowed, created_at, last_used_at, revoked_at";

fn sha256(token: &str) -> [u8; HASH_LEN] {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = [0u8; HASH_LEN];
    out.copy_from_slice(&digest);
    out
}

/// The token digest the vault and the Projects mirror both store. Shared so
/// the two lookups can never drift apart.
pub fn token_digest(token: &str) -> [u8; HASH_LEN] {
    sha256(token)
}

fn random_token() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    rand::fill(&mut bytes[..]);
    format!("{TOKEN_PREFIX}{}", B64URL.encode(bytes))
}

/// The hint shown next to an app: the prefix and the first few characters.
fn token_hint(token: &str) -> String {
    token.chars().take(TOKEN_PREFIX.len() + 6).collect()
}

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<App> {
    let id: String = r.get(0)?;
    let scopes: String = r.get(3)?;
    Ok(App {
        id: Uuid::parse_str(&id).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: r.get(1)?,
        token_hint: r.get(2)?,
        // Scopes written by a newer Horus may carry fields this one does not
        // know; keep them rather than failing to list the app.
        scopes: AppScopes::from_json(&scopes).unwrap_or_default(),
        cloud_allowed: r.get::<_, i64>(4)? != 0,
        created_at: r.get(5)?,
        last_used_at: r.get(6)?,
        revoked_at: r.get(7)?,
    })
}

/// Every app, newest first, revoked ones included so the log survives a revoke.
pub fn list(conn: &Connection) -> Result<Vec<App>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {APP_COLUMNS} FROM apps ORDER BY created_at DESC, id"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn get(conn: &Connection, app_id: Uuid) -> Result<Option<App>> {
    Ok(conn
        .query_row(
            &format!("SELECT {APP_COLUMNS} FROM apps WHERE id = ?1"),
            [app_id.to_string()],
            from_row,
        )
        .optional()?)
}

/// Pair a new app. Returns the app and its token; the token is not stored, so
/// this is the only time Horus can show it.
pub fn create(
    conn: &Connection,
    name: &str,
    scopes: AppScopes,
    cloud_allowed: bool,
    now: i64,
) -> Result<(App, String)> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidInput("give the app a name".into()));
    }
    if name.chars().count() > MAX_APP_NAME_CHARS {
        return Err(Error::InvalidInput(format!(
            "the name is longer than {MAX_APP_NAME_CHARS} characters"
        )));
    }
    let scopes = scopes.normalised();
    scopes.validate()?;
    if !scopes.allows_life()
        && !scopes.allows(super::scopes::COLLECTIONS_READ)
        && !scopes.allows(super::scopes::SEMANTIC_READ)
        && !scopes.allows(super::scopes::PROJECTS_READ)
        && !scopes.allows(super::scopes::PROJECTS_WRITE)
        && !scopes.allows(super::scopes::CALENDAR_READ)
        && !scopes.allows(super::scopes::MAIL_READ)
    {
        return Err(Error::InvalidInput(
            "the app needs at least one read scope".into(),
        ));
    }
    for subtree in &scopes.subtrees {
        let exists: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pages WHERE id = ?1 AND deleted_at IS NULL)",
            [subtree.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::InvalidInput(format!(
                "subtree filter {subtree} is not a live page"
            )));
        }
    }

    let token = random_token();
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO apps (id, name, token_hash, token_hint, scopes, cloud_allowed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id.to_string(),
            name,
            &sha256(&token)[..],
            token_hint(&token),
            scopes.to_json(),
            cloud_allowed as i64,
            now
        ],
    )?;
    let app = App {
        id,
        name: name.to_owned(),
        token_hint: token_hint(&token),
        scopes,
        cloud_allowed,
        created_at: now,
        last_used_at: None,
        revoked_at: None,
    };
    Ok((app, token))
}

/// Replace an app's name, scopes and cloud switch. A revoked app cannot be
/// edited back into use: pair a new one instead.
pub fn update(
    conn: &Connection,
    app_id: Uuid,
    name: Option<&str>,
    scopes: Option<AppScopes>,
    cloud_allowed: Option<bool>,
) -> Result<App> {
    let current = get(conn, app_id)?.ok_or(Error::InvalidInput("no such app".into()))?;
    if current.is_revoked() {
        return Err(Error::InvalidInput("that app was revoked".into()));
    }
    let name = match name {
        Some(name) => {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_APP_NAME_CHARS {
                return Err(Error::InvalidInput(
                    "the app needs a name of 80 characters or fewer".into(),
                ));
            }
            name.to_owned()
        }
        None => current.name.clone(),
    };
    let scopes = match scopes {
        Some(scopes) => {
            let scopes = scopes.normalised();
            scopes.validate()?;
            for subtree in &scopes.subtrees {
                let exists: bool = conn.query_row(
                    "SELECT EXISTS (SELECT 1 FROM pages WHERE id = ?1 AND deleted_at IS NULL)",
                    [subtree.to_string()],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Err(Error::InvalidInput(format!(
                        "subtree filter {subtree} is not a live page"
                    )));
                }
            }
            scopes
        }
        None => current.scopes.clone(),
    };
    let cloud_allowed = cloud_allowed.unwrap_or(current.cloud_allowed);
    conn.execute(
        "UPDATE apps SET name = ?2, scopes = ?3, cloud_allowed = ?4 WHERE id = ?1",
        params![
            app_id.to_string(),
            name,
            scopes.to_json(),
            cloud_allowed as i64
        ],
    )?;
    Ok(App {
        name,
        scopes,
        cloud_allowed,
        ..current
    })
}

/// Cut an app off. Its token stops working immediately, and open sessions are
/// refused on their next request because the app is looked up each time.
pub fn revoke(conn: &Connection, app_id: Uuid, now: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE apps SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
        params![app_id.to_string(), now],
    )?;
    if changed == 0 {
        // Either already revoked or never existed; distinguish for a clear error.
        if get(conn, app_id)?.is_none() {
            return Err(Error::InvalidInput("no such app".into()));
        }
    }
    Ok(())
}

/// Token to app: hash, lookup, constant-time compare, revoke check.
pub fn authenticate(conn: &Connection, token: &str) -> DoorResult<App> {
    // Reject the obvious shapes before touching the database: an empty or
    // prefix-less string cannot be one of our tokens.
    if token.len() < TOKEN_PREFIX.len() + 8 || !token.starts_with(TOKEN_PREFIX) {
        return Err(DoorError::unauthorized());
    }
    let presented = sha256(token);
    let found: Option<(App, Vec<u8>)> = conn
        .query_row(
            &format!("SELECT {APP_COLUMNS}, token_hash FROM apps WHERE token_hash = ?1"),
            [&presented[..]],
            |r| Ok((from_row(r)?, r.get(8)?)),
        )
        .optional()
        .map_err(|_| DoorError::internal())?;
    let (app, stored) = found.ok_or_else(DoorError::unauthorized)?;
    // Constant time, so a wrong token cannot be found byte by byte.
    if stored.len() != presented.len() || !bool::from(stored.ct_eq(&presented)) {
        return Err(DoorError::unauthorized());
    }
    if app.is_revoked() {
        return Err(DoorError::unauthorized());
    }
    Ok(app)
}

/// Remember that an app was used, so the screen can show it.
pub fn touch(conn: &Connection, app_id: Uuid, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE apps SET last_used_at = ?2 WHERE id = ?1",
        params![app_id.to_string(), now],
    )?;
    Ok(())
}

/// Apps that can still use the door (paired and not revoked).
pub fn active_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM apps WHERE revoked_at IS NULL",
        [],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::vault::DatabaseKey;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store =
            Store::open(&dir.path().join("v.db"), &DatabaseKey::from_bytes([7; 32])).unwrap();
        (dir, store)
    }

    #[test]
    fn a_token_authenticates_once_and_only_its_hash_is_stored() {
        let (_dir, store) = store();
        let (app, token) = create(
            store.conn(),
            "Claude Code",
            AppScopes::life_read(),
            false,
            1_000,
        )
        .unwrap();
        assert!(token.starts_with(TOKEN_PREFIX));
        assert_eq!(app.name, "Claude Code");

        let found = authenticate(store.conn(), &token).unwrap();
        assert_eq!(found.id, app.id);
        assert_eq!(found.scopes, AppScopes::life_read());

        // The token itself is nowhere in the database.
        let stored: Vec<u8> = store
            .conn()
            .query_row("SELECT token_hash FROM apps", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, sha256(&token)[..].to_vec());
        assert!(!stored
            .windows(token.len().min(stored.len()))
            .any(|w| w == token.as_bytes()));
    }

    #[test]
    fn wrong_and_revoked_tokens_are_unauthorized() {
        let (_dir, store) = store();
        let (app, token) = create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        let other = random_token();
        assert_eq!(
            authenticate(store.conn(), &other).unwrap_err().code,
            crate::door::DoorErrorCode::Unauthorized
        );
        assert_eq!(
            authenticate(store.conn(), "").unwrap_err().code,
            crate::door::DoorErrorCode::Unauthorized
        );
        assert_eq!(
            authenticate(store.conn(), "not-a-token").unwrap_err().code,
            crate::door::DoorErrorCode::Unauthorized
        );

        revoke(store.conn(), app.id, 2).unwrap();
        assert_eq!(
            authenticate(store.conn(), &token).unwrap_err().code,
            crate::door::DoorErrorCode::Unauthorized
        );
        assert_eq!(active_count(store.conn()).unwrap(), 0);
    }

    #[test]
    fn revoking_twice_is_harmless_and_an_unknown_app_is_reported() {
        let (_dir, store) = store();
        let (app, _token) = create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        revoke(store.conn(), app.id, 2).unwrap();
        revoke(store.conn(), app.id, 3).unwrap();
        assert!(matches!(
            revoke(store.conn(), Uuid::now_v7(), 4),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn apps_need_a_name_and_a_read_scope() {
        let (_dir, store) = store();
        assert!(matches!(
            create(store.conn(), "  ", AppScopes::life_read(), false, 1),
            Err(Error::InvalidInput(_))
        ));
        let no_read = AppScopes {
            sections: std::collections::BTreeSet::from(
                [crate::door::scopes::LIFE_INBOX.to_owned()],
            ),
            ..Default::default()
        };
        assert!(matches!(
            create(store.conn(), "Writer", no_read, false, 1),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn scopes_and_the_cloud_switch_can_be_changed_but_not_after_revoke() {
        let (_dir, store) = store();
        let (app, _token) = create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        let updated = update(
            store.conn(),
            app.id,
            Some("Renamed"),
            Some(AppScopes {
                tags: std::collections::BTreeSet::from(["chem".to_owned()]),
                ..Default::default()
            }),
            Some(true),
        )
        .unwrap();
        assert_eq!(updated.name, "Renamed");
        assert!(updated.cloud_allowed);
        assert_eq!(updated.scopes.tags.len(), 1);

        revoke(store.conn(), app.id, 5).unwrap();
        assert!(update(store.conn(), app.id, Some("x"), None, None).is_err());
    }

    #[test]
    fn last_used_is_recorded_per_use() {
        let (_dir, store) = store();
        let (app, _token) = create(store.conn(), "A", AppScopes::life_read(), false, 1).unwrap();
        assert!(app.last_used_at.is_none());
        touch(store.conn(), app.id, 99).unwrap();
        assert_eq!(
            get(store.conn(), app.id).unwrap().unwrap().last_used_at,
            Some(99)
        );
    }
}
