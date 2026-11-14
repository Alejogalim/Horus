//! The one-time move of projects out of the vault and into `projects.db`.
//!
//! Runs at the first unlock after the update. It copies the project rows and
//! their folders, converts the old "Tour …" Life notes into tour rows, verifies
//! that everything arrived, and only then removes the project rows from the
//! vault. A marker in `projects.db` records that it finished.
//!
//! Safe if interrupted: the copy uses `INSERT OR IGNORE` with the same ids, a
//! tour keeps the Life page's id, and the delete is idempotent, so a second run
//! finishes the job without creating anything twice.
//!
//! The Life pages themselves are never deleted. Their text stays where it is;
//! the Projects screens show them while the vault is unlocked (decision 0004).

use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::tours::{is_tour_title, parse_tour};
use super::ProjectStore;
use crate::domain::Workspace;
use crate::{Error, Result};

/// The settings key that records a finished move.
pub const MARKER: &str = "migrated_from_vault";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MigrationOutcome {
    /// False when the marker said the move was already done.
    pub ran: bool,
    pub projects_copied: usize,
    pub folders_copied: usize,
    pub tours_copied: usize,
}

struct VaultProject {
    id: String,
    name: String,
    created_at: i64,
    updated_at: i64,
}

/// Move projects, folders and tours out of the vault. Idempotent.
pub fn migrate_from_vault(
    workspace: &mut Workspace,
    store: &mut ProjectStore,
) -> Result<MigrationOutcome> {
    if store.setting(MARKER)?.as_deref() == Some("1") {
        return Ok(MigrationOutcome::default());
    }

    // 1. Read everything out of the vault before writing anything.
    let projects: Vec<VaultProject> = {
        let conn = workspace.store().conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, created_at, updated_at FROM projects WHERE deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(VaultProject {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let folders: Vec<(String, String)> = {
        let conn = workspace.store().conn();
        let mut stmt = conn.prepare("SELECT project_id, path FROM project_folders")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let tour_pages: Vec<(Uuid, Uuid, String)> = {
        let conn = workspace.store().conn();
        let mut stmt = conn.prepare(
            "SELECT id, project_id, title FROM pages
             WHERE project_id IS NOT NULL AND deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(id, project, title)| {
                if !is_tour_title(&title) {
                    return None;
                }
                Some((
                    Uuid::parse_str(&id).ok()?,
                    Uuid::parse_str(&project).ok()?,
                    title,
                ))
            })
            .collect()
    };

    // 2. Copy into projects.db. Ids are kept, so a retry writes nothing new.
    let now = super::now_ms();
    {
        let tx = store.conn.transaction()?;
        for project in &projects {
            tx.execute(
                "INSERT OR IGNORE INTO projects (id, name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    project.id,
                    project.name,
                    project.created_at,
                    project.updated_at
                ],
            )?;
        }
        for (project_id, path) in &folders {
            tx.execute(
                "INSERT INTO project_folders (project_id, path) VALUES (?1, ?2)
                 ON CONFLICT(project_id) DO UPDATE SET path = excluded.path",
                params![project_id, path],
            )?;
        }
        tx.commit()?;
    }

    // 3. Convert tour notes. The Life page's id becomes the tour's id, which
    // also makes a second run idempotent.
    let mut tours_copied = 0usize;
    for (page_id, project_id, title) in tour_pages {
        let state = workspace.load_page(page_id)?;
        let text = crate::domain::page_plain_text(
            &state.state,
            &crate::domain::MarkdownOptions::default(),
        )?;
        let stops = parse_tour(&text);
        let tour_title = title_for_tour(&title);
        tours_copied += 1;
        let tx = store.conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO tours (id, project_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![page_id.to_string(), project_id.to_string(), tour_title, now],
        )?;
        tx.execute(
            "DELETE FROM tour_steps WHERE tour_id = ?1",
            [page_id.to_string()],
        )?;
        for (position, stop) in stops.iter().enumerate() {
            tx.execute(
                "INSERT INTO tour_steps (tour_id, position, path, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    page_id.to_string(),
                    position as i64,
                    stop.path,
                    stop.text,
                    now
                ],
            )?;
        }
        tx.commit()?;
    }

    // 4. Verify before deleting anything: every vault project and folder is
    // now in the plain store.
    for project in &projects {
        let present: bool = store.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1 AND deleted_at IS NULL)",
            [&project.id],
            |r| r.get(0),
        )?;
        if !present {
            return Err(Error::InvalidInput(
                "the projects move stopped before deleting anything: a project did not arrive"
                    .into(),
            ));
        }
    }
    for (project_id, path) in &folders {
        let present: Option<String> = store
            .conn
            .query_row(
                "SELECT path FROM project_folders WHERE project_id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .optional()?;
        if present.as_deref() != Some(path.as_str()) {
            return Err(Error::InvalidInput(
                "the projects move stopped before deleting anything: a folder did not arrive"
                    .into(),
            ));
        }
    }

    // 5. Delete the moved rows from the vault, in one transaction, then mark
    // the move finished. A crash before the marker leaves the plain store
    // holding the truth, and a retry deletes nothing more.
    {
        let tx = workspace.store().conn().unchecked_transaction()?;
        tx.execute("DELETE FROM project_folders", [])?;
        tx.execute("DELETE FROM projects", [])?;
        tx.commit()?;
    }
    store.set_setting(MARKER, "1")?;

    Ok(MigrationOutcome {
        ran: true,
        projects_copied: projects.len(),
        folders_copied: folders.len(),
        tours_copied,
    })
}

/// The tour's title: the note's title without a trailing colon or dashes.
fn title_for_tour(title: &str) -> String {
    let title = title.trim();
    let title = title.trim_end_matches([':', '-', '–', '—']).trim();
    if title.is_empty() {
        "Tour".to_owned()
    } else {
        title.to_owned()
    }
}

/// The marker as a plain query, so a test can inspect it.
pub fn is_migrated(conn: &Connection) -> Result<bool> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [MARKER], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(value.as_deref() == Some("1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;

    fn workspace(dir: &Path) -> Workspace {
        Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap()
    }

    /// A project row in the vault, as the old version wrote it.
    fn vault_project(ws: &Workspace, folder: &Path) -> Uuid {
        let id = Uuid::now_v7();
        ws.store()
            .conn()
            .execute(
                "INSERT INTO projects (id, name, created_at, updated_at, hlc, device_id)
                 VALUES (?1, 'Thesis', 1, 1, 'x', 'd')",
                [id.to_string()],
            )
            .unwrap();
        ws.store()
            .conn()
            .execute(
                "INSERT INTO project_folders (project_id, path) VALUES (?1, ?2)",
                rusqlite::params![id.to_string(), folder.to_str().unwrap()],
            )
            .unwrap();
        id
    }

    /// Put a page's body into the vault the way the editor does.
    fn write_page(ws: &mut Workspace, page_id: Uuid, text: &str) {
        use yrs::{Doc, ReadTxn, Transact, XmlElementPrelim, XmlFragment, XmlTextPrelim};
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("default");
        {
            let mut txn = doc.transact_mut();
            for line in text.lines() {
                let paragraph = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                paragraph.push_back(&mut txn, XmlTextPrelim::new(line));
            }
        }
        let txn = doc.transact();
        let update = txn.encode_state_as_update_v1(&yrs::StateVector::default());
        ws.append_update(page_id, &update).unwrap();
    }

    #[test]
    fn projects_folders_and_tours_move_out_of_the_vault_once() {
        let vault_dir = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let mut ws = workspace(vault_dir.path());
        let project_id = vault_project(&ws, code.path());
        let note = ws
            .create_page("Design notes", Some(project_id), None)
            .unwrap();
        let tour = ws
            .create_page("Tour: the core", Some(project_id), None)
            .unwrap();
        write_page(
            &mut ws,
            tour.id,
            "Tour of the core\n- src/main.rs: Start at the entry point.\n- src/lib.rs: Then the library.",
        );

        let mut store = ProjectStore::open(vault_dir.path()).unwrap();
        let outcome = migrate_from_vault(&mut ws, &mut store).unwrap();
        assert!(outcome.ran);
        assert_eq!(outcome.projects_copied, 1);
        assert_eq!(outcome.folders_copied, 1);
        assert_eq!(outcome.tours_copied, 1);

        // The plain store holds the project and the tour, and opens without a
        // passphrase.
        let moved = store.list_projects().unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].id, project_id);
        assert_eq!(
            moved[0].path,
            Some(
                code.path()
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            )
        );
        let tours = store.tours(project_id).unwrap();
        assert_eq!(tours.len(), 1);
        assert_eq!(tours[0].id, tour.id);
        assert_eq!(tours[0].title, "Tour: the core");
        assert_eq!(tours[0].steps.len(), 2);
        assert_eq!(tours[0].steps[0].path, "src/main.rs");
        assert_eq!(tours[0].steps[0].note, "Start at the entry point.");

        // The Life pages stay exactly as they were; only the project rows left.
        let pages = ws.list_pages().unwrap();
        assert_eq!(pages.len(), 2);
        assert!(pages.iter().any(|page| page.id == note.id));
        let vault_projects: i64 = ws
            .store()
            .conn()
            .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))
            .unwrap();
        assert_eq!(vault_projects, 0, "the moved project rows are gone");

        // A second run does nothing at all.
        let again = migrate_from_vault(&mut ws, &mut store).unwrap();
        assert!(!again.ran);
        assert_eq!(store.tours(project_id).unwrap().len(), 1);
    }

    #[test]
    fn an_interrupted_move_finishes_without_duplicating_anything() {
        let vault_dir = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let mut ws = workspace(vault_dir.path());
        let project_id = vault_project(&ws, code.path());
        let tour = ws.create_page("Tour", Some(project_id), None).unwrap();
        write_page(&mut ws, tour.id, "- a.txt: First.");

        let mut store = ProjectStore::open(vault_dir.path()).unwrap();
        // Simulate a crash after the copy but before the vault rows were
        // removed: the plain store has the row, the vault still has it too,
        // and there is no marker.
        store
            .conn()
            .execute(
                "INSERT INTO projects (id, name, created_at, updated_at)
                 VALUES (?1, 'Thesis', 1, 1)",
                [project_id.to_string()],
            )
            .unwrap();
        assert!(!is_migrated(store.conn()).unwrap());

        let outcome = migrate_from_vault(&mut ws, &mut store).unwrap();
        assert!(outcome.ran);
        assert_eq!(store.list_projects().unwrap().len(), 1);
        assert_eq!(store.tours(project_id).unwrap().len(), 1);
        assert_eq!(store.tours(project_id).unwrap()[0].steps.len(), 1);
        assert_eq!(
            ws.store()
                .conn()
                .query_row("SELECT count(*) FROM projects", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
