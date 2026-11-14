//! The mirror of vault apps that may use Projects, kept in `projects.db`.
//!
//! The app registry itself stays in the encrypted vault. Projects must keep
//! answering while the vault is locked, so this database keeps only what a
//! Projects request needs to authenticate: the app id, name, token hash, the
//! app's scopes, its revoked flag and its cloud switch. The mirror is updated
//! in the same operation as pair, update and revoke, and fully resynced at
//! every unlock. An app without a Projects scope is never mirrored.
//!
//! The token is still compared in constant time, and the stored value is its
//! SHA-256, never the token itself.

use rusqlite::{params, Connection, OptionalExtension};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::door::apps::{self, App, TOKEN_PREFIX};
use crate::door::error::{DoorError, DoorResult};
use crate::door::scopes::{AppScopes, PROJECTS_READ, PROJECTS_WRITE};
use crate::Result;

/// Whether an app's scopes include anything that opens Projects.
pub fn has_projects_scope(scopes: &AppScopes) -> bool {
    scopes.allows(PROJECTS_READ) || scopes.allows(PROJECTS_WRITE)
}

/// Only the columns a Projects request needs. The token hint, creation time
/// and last use stay in the vault's registry.
const COLUMNS: &str = "id, name, scopes, cloud_allowed, revoked_at";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<App> {
    let id: String = r.get(0)?;
    let scopes: String = r.get(2)?;
    Ok(App {
        id: Uuid::parse_str(&id).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: r.get(1)?,
        // The mirror does not store the hint; nothing a Projects request
        // answers shows it.
        token_hint: String::new(),
        scopes: AppScopes::from_json(&scopes).unwrap_or_default(),
        cloud_allowed: r.get::<_, i64>(3)? != 0,
        created_at: 0,
        last_used_at: None,
        revoked_at: r.get(4)?,
    })
}

/// Add, update or remove one app's mirror row, matching the vault's state.
/// The hash is copied from the vault row, which is the only place it lives.
pub fn mirror_put_with_hash(conn: &Connection, app: &App, vault: &Connection) -> Result<()> {
    if !has_projects_scope(&app.scopes) {
        conn.execute("DELETE FROM apps WHERE id = ?1", [app.id.to_string()])?;
        return Ok(());
    }
    let hash: Option<Vec<u8>> = vault
        .query_row(
            "SELECT token_hash FROM apps WHERE id = ?1",
            [app.id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    match hash {
        Some(hash) => upsert(conn, app, &hash),
        None => Ok(()),
    }
}

fn upsert(conn: &Connection, app: &App, hash: &[u8]) -> Result<()> {
    conn.execute(
        "INSERT INTO apps (id, name, token_hash, scopes, cloud_allowed, revoked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             token_hash = excluded.token_hash,
             scopes = excluded.scopes,
             cloud_allowed = excluded.cloud_allowed,
             revoked_at = excluded.revoked_at",
        params![
            app.id.to_string(),
            app.name,
            hash,
            app.scopes.to_json(),
            app.cloud_allowed as i64,
            app.revoked_at
        ],
    )?;
    Ok(())
}

/// Make the mirror exactly match the vault's apps: every app with a Projects
/// scope, nothing else. Runs at every unlock.
pub fn mirror_sync(conn: &mut Connection, vault: &Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM apps", [])?;
    let apps = apps::list(vault)?;
    for app in apps.iter().filter(|app| has_projects_scope(&app.scopes)) {
        if let Some(hash) = vault
            .query_row(
                "SELECT token_hash FROM apps WHERE id = ?1",
                [app.id.to_string()],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
        {
            upsert(&tx, app, &hash)?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Drop every mirrored app, e.g. when the vault is deleted.
pub fn mirror_clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM apps", [])?;
    Ok(())
}

/// Every mirrored row, revoked ones included. Used to tell "the door is up but
/// this token is refused" from "no app was ever mirrored, so the door is off".
pub fn mirror_row_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM apps", [], |r| r.get(0))?)
}

/// Apps that can still use Projects (mirrored and not revoked).
pub fn mirror_active_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM apps WHERE revoked_at IS NULL",
        [],
        |r| r.get(0),
    )?)
}

/// Token to app against the mirror: hash, lookup, constant-time compare,
/// revoke check. The same rules as the vault's lookup.
pub fn authenticate(conn: &Connection, token: &str) -> DoorResult<App> {
    if token.len() < TOKEN_PREFIX.len() + 8 || !token.starts_with(TOKEN_PREFIX) {
        return Err(DoorError::unauthorized());
    }
    let presented = apps::token_digest(token);
    let found: Option<(App, Vec<u8>)> = conn
        .query_row(
            &format!("SELECT {COLUMNS}, token_hash FROM apps WHERE token_hash = ?1"),
            [&presented[..]],
            |r| Ok((from_row(r)?, r.get(5)?)),
        )
        .optional()
        .map_err(|_| DoorError::internal())?;
    let (app, stored) = found.ok_or_else(DoorError::unauthorized)?;
    if stored.len() != presented.len() || !bool::from(stored.ct_eq(&presented)) {
        return Err(DoorError::unauthorized());
    }
    if app.is_revoked() {
        return Err(DoorError::unauthorized());
    }
    Ok(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::scopes::LIFE_READ;
    use crate::projects::ProjectStore;
    use crate::store::Store;
    use crate::vault::DatabaseKey;
    use std::collections::BTreeSet;

    fn vault() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store =
            Store::open(&dir.path().join("v.db"), &DatabaseKey::from_bytes([4; 32])).unwrap();
        (dir, store)
    }

    fn projects(dir: &std::path::Path) -> ProjectStore {
        ProjectStore::open(dir).unwrap()
    }

    fn scopes(sections: &[&str]) -> AppScopes {
        AppScopes {
            sections: sections.iter().map(|s| (*s).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_apps_with_a_projects_scope_are_mirrored() {
        let (dir, vault) = vault();
        let store = projects(dir.path());
        let (life, _) =
            apps::create(vault.conn(), "Life reader", scopes(&[LIFE_READ]), false, 1).unwrap();
        let (reader, read_token) = apps::create(
            vault.conn(),
            "Project reader",
            scopes(&[PROJECTS_READ]),
            false,
            2,
        )
        .unwrap();
        let (writer, write_token) = apps::create(
            vault.conn(),
            "Project writer",
            scopes(&[PROJECTS_READ, PROJECTS_WRITE]),
            true,
            3,
        )
        .unwrap();

        mirror_put_with_hash(store.conn(), &life, vault.conn()).unwrap();
        mirror_put_with_hash(store.conn(), &reader, vault.conn()).unwrap();
        mirror_put_with_hash(store.conn(), &writer, vault.conn()).unwrap();
        assert_eq!(mirror_active_count(store.conn()).unwrap(), 2);

        assert_eq!(
            authenticate(store.conn(), &read_token).unwrap().name,
            "Project reader"
        );
        let found = authenticate(store.conn(), &write_token).unwrap();
        assert!(found.cloud_allowed);
        assert!(found.scopes.allows(PROJECTS_WRITE));
        assert_eq!(
            authenticate(store.conn(), "horus_bad").unwrap_err().code,
            crate::door::DoorErrorCode::Unauthorized
        );
    }

    #[test]
    fn removing_the_scope_or_revoking_removes_access_at_once() {
        let (dir, vault) = vault();
        let store = projects(dir.path());
        let (app, token) =
            apps::create(vault.conn(), "Reader", scopes(&[PROJECTS_READ]), false, 1).unwrap();
        mirror_put_with_hash(store.conn(), &app, vault.conn()).unwrap();
        assert!(authenticate(store.conn(), &token).is_ok());

        let changed =
            apps::update(vault.conn(), app.id, None, Some(scopes(&[LIFE_READ])), None).unwrap();
        mirror_put_with_hash(store.conn(), &changed, vault.conn()).unwrap();
        assert_eq!(mirror_active_count(store.conn()).unwrap(), 0);
        assert!(authenticate(store.conn(), &token).is_err());

        // Re-add, then revoke.
        let changed = apps::update(
            vault.conn(),
            app.id,
            None,
            Some(scopes(&[PROJECTS_READ])),
            None,
        )
        .unwrap();
        mirror_put_with_hash(store.conn(), &changed, vault.conn()).unwrap();
        apps::revoke(vault.conn(), app.id, 9).unwrap();
        let revoked = apps::get(vault.conn(), app.id).unwrap().unwrap();
        mirror_put_with_hash(store.conn(), &revoked, vault.conn()).unwrap();
        assert_eq!(mirror_active_count(store.conn()).unwrap(), 0);
        assert!(authenticate(store.conn(), &token).is_err());
    }

    #[test]
    fn a_full_sync_matches_the_vault_exactly() {
        let (dir, vault) = vault();
        let mut store = projects(dir.path());
        // Stale row that no longer exists in the vault.
        store
            .conn()
            .execute(
                "INSERT INTO apps (id, name, token_hash, scopes, cloud_allowed)
                 VALUES ('stale', 'Gone', x'00', '{\"sections\":[\"projects:read\"]}', 0)",
                [],
            )
            .unwrap();
        let (_life, _) =
            apps::create(vault.conn(), "Life", scopes(&[LIFE_READ]), false, 1).unwrap();
        let (_reader, token) =
            apps::create(vault.conn(), "Reader", scopes(&[PROJECTS_READ]), false, 1).unwrap();
        mirror_sync(store.conn_mut(), vault.conn()).unwrap();
        assert_eq!(mirror_active_count(store.conn()).unwrap(), 1);
        assert!(authenticate(store.conn(), &token).is_ok());
    }

    #[test]
    fn the_mirror_stores_only_the_six_allowed_columns() {
        let (dir, _vault) = vault();
        let store = projects(dir.path());
        let mut stmt = store
            .conn()
            .prepare("SELECT name FROM pragma_table_info('apps') ORDER BY cid")
            .unwrap();
        let columns: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            columns,
            [
                "id",
                "name",
                "token_hash",
                "scopes",
                "cloud_allowed",
                "revoked_at"
            ]
        );
    }

    #[test]
    fn a_default_scope_set_does_not_include_projects() {
        assert!(!has_projects_scope(&AppScopes::default()));
        let mut set = BTreeSet::new();
        set.insert(PROJECTS_WRITE.to_owned());
        assert!(has_projects_scope(&AppScopes {
            sections: set,
            ..Default::default()
        }));
    }
}
