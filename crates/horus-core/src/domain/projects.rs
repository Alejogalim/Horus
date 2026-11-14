//! Projects: a vault record plus, on this device, the folder it points at.
//!
//! Only the project's name and its notes are stored in the vault. File names
//! are read from disk on demand and never written to the database.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{clean_title, parse_uuid, Workspace};
use crate::{Error, Result};

/// A folder listing stops after this many entries.
pub const MAX_DIR_ENTRIES: usize = 400;

/// Folders that are never worth drawing: dependencies and build output.
pub(super) const SKIPPED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "__pycache__",
    "venv",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub id: Uuid,
    pub name: String,
    pub created_at: i64,
    /// The folder on this device, if one is linked.
    pub path: Option<String>,
    /// Whether that folder exists right now.
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileEntry {
    pub name: String,
    /// Path relative to the project folder, with `/` separators.
    pub rel_path: String,
    pub is_dir: bool,
}

pub(super) fn ensure_project(conn: &Connection, project_id: Uuid) -> Result<()> {
    let found: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1 AND deleted_at IS NULL)",
        [project_id.to_string()],
        |r| r.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::ProjectNotFound(project_id))
    }
}

impl Workspace {
    /// Register `folder` as a project named after it. Adding a folder that is
    /// already a project returns that project.
    pub fn add_project(&mut self, folder: &Path) -> Result<ProjectSummary> {
        let folder = folder
            .canonicalize()
            .ok()
            .filter(|p| p.is_dir())
            .ok_or_else(|| Error::InvalidInput("that is not a folder".into()))?;
        let path = folder
            .to_str()
            .ok_or_else(|| Error::InvalidInput("the folder path is not valid text".into()))?
            .to_owned();
        if let Some(existing) = self
            .list_projects()?
            .into_iter()
            .find(|p| p.path.as_deref() == Some(&path))
        {
            return Ok(existing);
        }
        let name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Project");
        let name = clean_title(name)?.to_owned();

        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        let tx = self.store.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO projects (id, name, created_at, updated_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![id.to_string(), name, now, hlc, self.device_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO project_folders (project_id, path) VALUES (?1, ?2)",
            params![id.to_string(), path],
        )?;
        tx.commit()?;
        Ok(ProjectSummary {
            id,
            name,
            created_at: now,
            path: Some(path),
            available: true,
        })
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT p.id, p.name, p.created_at, f.path
             FROM projects p LEFT JOIN project_folders f ON f.project_id = p.id
             WHERE p.deleted_at IS NULL ORDER BY p.id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let path: Option<String> = r.get(3)?;
            Ok(ProjectSummary {
                id: parse_uuid(0, &id)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                available: path.as_deref().is_some_and(|p| Path::new(p).is_dir()),
                path,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_project(&mut self, project_id: Uuid, name: &str) -> Result<()> {
        let name = clean_title(name)?;
        if name.is_empty() {
            return Err(Error::InvalidInput("a project needs a name".into()));
        }
        let (now, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE projects SET name = ?2, updated_at = ?3, hlc = ?4, device_id = ?5
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                project_id.to_string(),
                name,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(Error::ProjectNotFound(project_id));
        }
        Ok(())
    }

    /// Point a project at a different folder on this device (the folder was
    /// moved, or the project came from another device).
    pub fn relink_project(&mut self, project_id: Uuid, folder: &Path) -> Result<()> {
        ensure_project(self.store.conn(), project_id)?;
        let path = folder
            .canonicalize()
            .ok()
            .filter(|p| p.is_dir())
            .and_then(|p| p.to_str().map(str::to_owned))
            .ok_or_else(|| Error::InvalidInput("that is not a folder".into()))?;
        self.store.conn().execute(
            "INSERT INTO project_folders (project_id, path) VALUES (?1, ?2)
             ON CONFLICT(project_id) DO UPDATE SET path = excluded.path",
            params![project_id.to_string(), path],
        )?;
        Ok(())
    }

    /// The real path of a file or folder inside a project, for opening it
    /// with another program. Refuses anything outside the project folder.
    pub fn project_path(&self, project_id: Uuid, rel_path: &str) -> Result<PathBuf> {
        let root = self.project_root(project_id)?;
        root.join(rel_path)
            .canonicalize()
            .ok()
            .filter(|p| p.starts_with(&root))
            .ok_or_else(|| Error::InvalidInput("no such file in this project".into()))
    }

    /// The real folder of a project on this device, resolved through symlinks.
    pub fn project_root(&self, project_id: Uuid) -> Result<PathBuf> {
        ensure_project(self.store.conn(), project_id)?;
        let root: Option<String> = self
            .store
            .conn()
            .query_row(
                "SELECT path FROM project_folders WHERE project_id = ?1",
                [project_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        root.map(PathBuf::from)
            .and_then(|p| p.canonicalize().ok())
            .ok_or(Error::FolderUnavailable)
    }

    /// Remove a project from Horus. The folder on disk is not touched, and the
    /// project's notes stay as ordinary pages.
    pub fn remove_project(&mut self, project_id: Uuid) -> Result<()> {
        let (now, hlc) = self.clock.tick();
        let device = self.device_id.to_string();
        let tx = self.store.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE projects SET deleted_at = ?2, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![project_id.to_string(), now, hlc, device],
        )?;
        if changed == 0 {
            return Err(Error::ProjectNotFound(project_id));
        }
        tx.execute(
            "DELETE FROM project_folders WHERE project_id = ?1",
            [project_id.to_string()],
        )?;
        tx.execute(
            "UPDATE pages SET project_id = NULL, hlc = ?2, device_id = ?3 WHERE project_id = ?1",
            params![project_id.to_string(), hlc, device],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The contents of one folder inside a project: folders first, then
    /// files, by name. `rel_dir` is relative to the project folder ("" is the
    /// folder itself). Hidden entries and dependency/build folders are left out.
    pub fn project_entries(&self, project_id: Uuid, rel_dir: &str) -> Result<Vec<FileEntry>> {
        let root = self.project_root(project_id)?;
        list_dir(&root, rel_dir)
    }
}

/// The git ignore rules that apply inside `root`: its own `.gitignore` and
/// every nested one on the way down to `dir`, deeper files winning, as git
/// does. Nothing above the project is read.
fn gitignore_rules(root: &Path, dir: &Path) -> ignore::gitignore::Gitignore {
    let mut builder = ignore::gitignore::GitignoreBuilder::new(root);
    let mut folders: Vec<&Path> = dir
        .ancestors()
        .take_while(|folder| folder.starts_with(root))
        .collect();
    folders.reverse();
    for folder in folders {
        let file = folder.join(".gitignore");
        if file.is_file() {
            // A bad pattern in one file is not a reason to hide the rest.
            let _ = builder.add(file);
        }
    }
    builder
        .build()
        .unwrap_or_else(|_| ignore::gitignore::Gitignore::empty())
}

/// Whether the project's `.gitignore` files ignore this path.
pub(super) fn is_gitignored(root: &Path, path: &Path) -> bool {
    let dir = path.parent().unwrap_or(root);
    gitignore_rules(root, dir)
        .matched_path_or_any_parents(path, path.is_dir())
        .is_ignore()
}

fn list_dir(root: &Path, rel_dir: &str) -> Result<Vec<FileEntry>> {
    // Resolving symlinks and `..` first, then checking the prefix, is what
    // keeps a request from reading outside the project folder.
    let dir = root
        .join(rel_dir)
        .canonicalize()
        .ok()
        .filter(|d| d.starts_with(root) && d.is_dir())
        .ok_or_else(|| Error::InvalidInput("no such folder in this project".into()))?;
    // A folder the project ignores is not shown by the walk, so it cannot be
    // opened from the tree either.
    if dir != root && is_gitignored(root, &dir) {
        return Err(Error::InvalidInput("no such folder in this project".into()));
    }

    let rules = gitignore_rules(root, &dir);
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let Ok(entry) = entry else { continue };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Symlinks are not followed: they can point anywhere on the disk.
        if name.starts_with('.') || kind.is_symlink() {
            continue;
        }
        let is_dir = kind.is_dir();
        if is_dir && SKIPPED_DIRS.contains(&name.as_str()) {
            continue;
        }
        if rules
            .matched_path_or_any_parents(entry.path(), is_dir)
            .is_ignore()
        {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root).map(Path::to_path_buf) else {
            continue;
        };
        let rel_path = rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect::<Vec<_>>()
            .join("/");
        entries.push(FileEntry {
            name,
            rel_path,
            is_dir,
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries.truncate(MAX_DIR_ENTRIES);
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;
    use std::fs;

    fn workspace(dir: &Path) -> Workspace {
        let pass = SecretString::from("correct horse battery".to_owned());
        Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
    }

    fn names(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn a_project_lists_its_folder_without_noise() {
        let vault = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        fs::create_dir_all(code.path().join("src/deep")).unwrap();
        fs::create_dir_all(code.path().join("node_modules/pkg")).unwrap();
        fs::create_dir_all(code.path().join(".git")).unwrap();
        fs::write(code.path().join("README.md"), "hi").unwrap();
        fs::write(code.path().join("src/main.rs"), "").unwrap();
        fs::write(code.path().join(".env"), "SECRET=1").unwrap();

        let mut ws = workspace(vault.path());
        let project = ws.add_project(code.path()).unwrap();
        assert!(project.available);

        let top = ws.project_entries(project.id, "").unwrap();
        assert_eq!(names(&top), ["src", "README.md"]);
        assert!(top[0].is_dir);

        let src = ws.project_entries(project.id, "src").unwrap();
        assert_eq!(names(&src), ["deep", "main.rs"]);
        assert_eq!(src[1].rel_path, "src/main.rs");

        // Adding the same folder again does not create a second project.
        assert_eq!(ws.add_project(code.path()).unwrap().id, project.id);
        assert_eq!(ws.list_projects().unwrap().len(), 1);
    }

    #[test]
    fn a_gitignored_entry_is_not_listed() {
        let vault = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let root = code.path();
        fs::write(root.join(".gitignore"), "*.log\nbuild-out/\n").unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/.gitignore"), "*.snap\n").unwrap();
        fs::write(root.join("src/keep.rs"), "").unwrap();
        fs::write(root.join("src/old.snap"), "").unwrap();
        fs::write(root.join("trace.log"), "").unwrap();
        fs::write(root.join("readme.md"), "").unwrap();
        fs::create_dir_all(root.join("build-out")).unwrap();
        fs::write(root.join("build-out/out.rs"), "").unwrap();

        let mut ws = workspace(vault.path());
        let project = ws.add_project(root).unwrap();

        assert_eq!(
            names(&ws.project_entries(project.id, "").unwrap()),
            ["src", "readme.md"]
        );
        assert_eq!(
            names(&ws.project_entries(project.id, "src").unwrap()),
            ["keep.rs"],
            "a nested .gitignore applies to its own folder"
        );
        // The ignored folder cannot be listed either.
        assert!(matches!(
            ws.project_entries(project.id, "build-out"),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn listing_cannot_leave_the_project_folder() {
        let vault = tempfile::tempdir().unwrap();
        let outer = tempfile::tempdir().unwrap();
        let code = outer.path().join("code");
        fs::create_dir_all(outer.path().join("private")).unwrap();
        fs::create_dir_all(&code).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outer.path().join("private"), code.join("escape")).unwrap();

        let mut ws = workspace(vault.path());
        let project = ws.add_project(&code).unwrap();
        for attempt in ["..", "../private", "/etc", "escape"] {
            assert!(
                matches!(
                    ws.project_entries(project.id, attempt),
                    Err(Error::InvalidInput(_))
                ),
                "{attempt} should be refused"
            );
        }
        // The symlink is not even listed.
        assert!(ws.project_entries(project.id, "").unwrap().is_empty());
    }

    #[test]
    fn removing_a_project_keeps_its_notes_and_a_missing_folder_is_reported() {
        let vault = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let mut ws = workspace(vault.path());
        let project = ws.add_project(code.path()).unwrap();
        let note = ws
            .create_page("Design notes", Some(project.id), None)
            .unwrap();
        assert_eq!(note.project_id, Some(project.id));

        // Folder deleted from disk: the project stays, flagged unavailable.
        drop(code);
        assert!(!ws.list_projects().unwrap()[0].available);
        assert!(matches!(
            ws.project_entries(project.id, ""),
            Err(Error::FolderUnavailable)
        ));

        ws.remove_project(project.id).unwrap();
        assert!(ws.list_projects().unwrap().is_empty());
        let pages = ws.list_pages().unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].project_id, None);
        assert!(matches!(
            ws.create_page("x", Some(project.id), None),
            Err(Error::ProjectNotFound(_))
        ));
    }

    #[test]
    fn rename_relink_and_resolving_paths() {
        let vault = tempfile::tempdir().unwrap();
        let old = tempfile::tempdir().unwrap();
        let moved = tempfile::tempdir().unwrap();
        fs::write(moved.path().join("main.rs"), "").unwrap();
        let mut ws = workspace(vault.path());
        let project = ws.add_project(old.path()).unwrap();

        ws.rename_project(project.id, "  Thesis  ").unwrap();
        assert_eq!(ws.list_projects().unwrap()[0].name, "Thesis");
        assert!(matches!(
            ws.rename_project(project.id, "  "),
            Err(Error::InvalidInput(_))
        ));

        drop(old);
        assert!(!ws.list_projects().unwrap()[0].available);
        ws.relink_project(project.id, moved.path()).unwrap();
        assert!(ws.list_projects().unwrap()[0].available);
        assert_eq!(
            names(&ws.project_entries(project.id, "").unwrap()),
            ["main.rs"]
        );

        let file = ws.project_path(project.id, "main.rs").unwrap();
        assert!(file.ends_with("main.rs") && file.is_file());
        for attempt in ["../", "/etc/passwd", "missing.rs"] {
            assert!(
                matches!(
                    ws.project_path(project.id, attempt),
                    Err(Error::InvalidInput(_))
                ),
                "{attempt} should be refused"
            );
        }
    }
}
