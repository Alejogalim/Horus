//! Backups: dated copies of the vault kept next to it, in `backups/`.
//!
//! A backup is the encrypted database plus the header as it was at that
//! moment, so it opens with the passphrase (and recovery key) that were valid
//! then. Nothing in a backup is ever decrypted. They protect against a damaged
//! file or a mistake, not against losing the disk: for that the folder has to
//! be copied somewhere else.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{now_ms, Workspace};
use crate::vault::{self, DATABASE_FILE, HEADER_FILE};
use crate::{Error, Result};

pub const BACKUP_DIR: &str = "backups";
/// Automatic backups older than the newest this many are deleted.
pub const BACKUPS_KEPT: usize = 7;
/// An automatic backup is made when the newest one is older than this.
pub const BACKUP_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupInfo {
    /// Folder name inside `backups/`: the creation time in Unix milliseconds.
    pub name: String,
    pub created_at: i64,
    pub size_bytes: u64,
}

fn backups_dir(vault_dir: &Path) -> PathBuf {
    vault_dir.join(BACKUP_DIR)
}

/// Backups in `vault_dir`, newest first. Works while the vault is locked.
pub fn list_backups(vault_dir: &Path) -> Result<Vec<BackupInfo>> {
    let entries = match fs::read_dir(backups_dir(vault_dir)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // Only finished backups: a numeric name holding both files.
        let Ok(created_at) = name.parse::<i64>() else {
            continue;
        };
        let database = entry.path().join(DATABASE_FILE);
        if !entry.path().join(HEADER_FILE).is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(&database) else {
            continue;
        };
        backups.push(BackupInfo {
            name,
            created_at,
            size_bytes: meta.len(),
        });
    }
    backups.sort_by_key(|b| std::cmp::Reverse(b.created_at));
    Ok(backups)
}

impl Workspace {
    /// Make a backup now and delete the ones beyond [`BACKUPS_KEPT`].
    pub fn backup(&self, vault_dir: &Path) -> Result<BackupInfo> {
        let root = backups_dir(vault_dir);
        fs::create_dir_all(&root)?;
        let mut created_at = now_ms();
        while root.join(created_at.to_string()).exists() {
            created_at += 1;
        }
        let name = created_at.to_string();
        // Built under a temporary name, so a half-written backup is never listed.
        let partial = root.join(format!("{name}.partial"));
        fs::create_dir(&partial)?;
        let result = (|| -> Result<()> {
            let target = partial.join(DATABASE_FILE);
            let target = target
                .to_str()
                .ok_or_else(|| Error::InvalidInput("the vault path is not valid text".into()))?;
            // A consistent copy of the live database, encrypted with the same key.
            self.store.conn().execute("VACUUM INTO ?1", [target])?;
            vault::copy_header(vault_dir, &partial.join(HEADER_FILE))?;
            // Projects are plain data, but they belong in a backup just the
            // same: a consistent copy of the live database.
            crate::projects::backup_into(vault_dir, &partial)?;
            // The encrypted document store is copied blob for blob. Each blob
            // is already encrypted, so no plaintext is written to a backup.
            self.backup_files_to(&partial.join(crate::domain::FILES_DIR))?;
            fs::File::open(partial.join(DATABASE_FILE))?.sync_all()?;
            fs::rename(&partial, root.join(&name))?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }

        let all = list_backups(vault_dir)?;
        for old in all.iter().skip(BACKUPS_KEPT) {
            let _ = fs::remove_dir_all(root.join(&old.name));
        }
        all.into_iter()
            .find(|b| b.name == name)
            .ok_or(Error::BackupNotFound(name))
    }

    /// Make a backup if the newest one is older than [`BACKUP_INTERVAL_MS`].
    pub fn backup_if_due(&self, vault_dir: &Path) -> Result<Option<BackupInfo>> {
        let newest = list_backups(vault_dir)?.first().map(|b| b.created_at);
        match newest {
            Some(at) if now_ms() - at < BACKUP_INTERVAL_MS => Ok(None),
            _ => self.backup(vault_dir).map(Some),
        }
    }
}

/// Put a backup in place of the current vault. The vault must be locked (no
/// open database). The files being replaced are not deleted: they are moved to
/// `backups/replaced-<time>/`.
pub fn restore_backup(vault_dir: &Path, name: &str) -> Result<()> {
    // Digits only, which also rules out any path trickery.
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BackupNotFound(name.to_owned()));
    }
    let source = backups_dir(vault_dir).join(name);
    if !source.join(HEADER_FILE).is_file() || !source.join(DATABASE_FILE).is_file() {
        return Err(Error::BackupNotFound(name.to_owned()));
    }

    // Copy first, so a failed copy leaves the current vault untouched.
    let staged_db = vault_dir.join("restore.partial.db");
    let staged_header = vault_dir.join("restore.partial.json");
    let staged = (|| -> Result<()> {
        fs::copy(source.join(DATABASE_FILE), &staged_db)?;
        fs::File::open(&staged_db)?.sync_all()?;
        fs::copy(source.join(HEADER_FILE), &staged_header)?;
        fs::File::open(&staged_header)?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = fs::remove_file(&staged_db);
        let _ = fs::remove_file(&staged_header);
        return Err(e);
    }

    // Projects are plain, so they can be staged before anything is moved.
    let staged_projects = vault_dir.join("restore.partial.projects.db");
    let backup_projects = source.join(crate::projects::DATABASE_FILE);
    if backup_projects.is_file() {
        fs::copy(&backup_projects, &staged_projects)?;
        fs::File::open(&staged_projects)?.sync_all()?;
    }

    // The encrypted document store is staged too, so a restore brings the
    // files back with the metadata that names them.
    let staged_files = vault_dir.join("restore.partial.files");
    let backup_files = source.join(crate::domain::FILES_DIR);
    if backup_files.is_dir() {
        copy_dir(&backup_files, &staged_files)?;
    }

    let aside = backups_dir(vault_dir).join(format!("replaced-{}", now_ms()));
    fs::create_dir_all(&aside)?;
    // The header goes first: without it there is no vault to half-open.
    for file in [
        HEADER_FILE.to_owned(),
        DATABASE_FILE.to_owned(),
        format!("{DATABASE_FILE}-wal"),
        format!("{DATABASE_FILE}-shm"),
        crate::projects::DATABASE_FILE.to_owned(),
        format!("{}-wal", crate::projects::DATABASE_FILE),
        format!("{}-shm", crate::projects::DATABASE_FILE),
        crate::domain::FILES_DIR.to_owned(),
    ] {
        let current = vault_dir.join(&file);
        if current.exists() {
            fs::rename(&current, aside.join(&file))?;
        }
    }
    fs::rename(&staged_db, vault::database_path(vault_dir))?;
    fs::rename(&staged_header, vault::header_path(vault_dir))?;
    if staged_projects.exists() {
        fs::rename(
            &staged_projects,
            vault_dir.join(crate::projects::DATABASE_FILE),
        )?;
    }
    if staged_files.is_dir() {
        fs::rename(&staged_files, vault_dir.join(crate::domain::FILES_DIR))?;
    }
    fs::File::open(vault_dir)?.sync_all()?;
    Ok(())
}

/// Copy a folder tree, creating the destination. Files keep their bytes.
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::KdfParams;
    use secrecy::SecretString;

    fn pass(text: &str) -> SecretString {
        SecretString::from(text.to_owned())
    }

    fn create(dir: &Path) -> Workspace {
        Workspace::create_with_params(dir, &pass("correct horse battery"), KdfParams::OWASP_MIN)
            .unwrap()
    }

    fn titles(ws: &Workspace) -> Vec<String> {
        ws.list_pages()
            .unwrap()
            .into_iter()
            .map(|p| p.title)
            .collect()
    }

    #[test]
    fn a_backup_restores_the_vault_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        ws.create_page("BackupMarkerTitle-51ce", None, None)
            .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        assert!(backup.size_bytes > 0);
        ws.create_page("Written after the backup", None, None)
            .unwrap();

        // The backup is encrypted like the vault itself.
        let bytes = fs::read(
            backups_dir(dir.path())
                .join(&backup.name)
                .join(DATABASE_FILE),
        )
        .unwrap();
        let needle = b"BackupMarkerTitle-51ce";
        assert!(!bytes.windows(needle.len()).any(|w| w == needle));

        // The passphrase changes after the backup: the backup keeps the old one.
        drop(ws);
        vault::change_passphrase(
            dir.path(),
            &pass("correct horse battery"),
            &pass("a newer passphrase"),
        )
        .unwrap();

        restore_backup(dir.path(), &backup.name).unwrap();
        let ws =
            Workspace::open(vault::unlock(dir.path(), &pass("correct horse battery")).unwrap())
                .unwrap();
        assert_eq!(titles(&ws), ["BackupMarkerTitle-51ce"]);

        // What was replaced is kept, not deleted, and is not listed as a backup.
        let aside: Vec<_> = fs::read_dir(backups_dir(dir.path()))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("replaced-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert!(backups_dir(dir.path())
            .join(&aside[0])
            .join(DATABASE_FILE)
            .is_file());
        assert_eq!(list_backups(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn only_the_newest_backups_are_kept_and_a_fresh_one_is_not_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        assert!(list_backups(dir.path()).unwrap().is_empty());
        assert!(ws.backup_if_due(dir.path()).unwrap().is_some());
        assert!(ws.backup_if_due(dir.path()).unwrap().is_none());

        let mut names = Vec::new();
        for _ in 0..BACKUPS_KEPT + 2 {
            names.push(ws.backup(dir.path()).unwrap().name);
        }
        let kept = list_backups(dir.path()).unwrap();
        assert_eq!(kept.len(), BACKUPS_KEPT);
        assert_eq!(kept[0].name, *names.last().unwrap());
        assert!(!kept.iter().any(|b| b.name == names[0]));
    }

    #[test]
    fn a_backup_carries_projects_db_and_restoring_brings_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        let mut projects = crate::projects::ProjectStore::open(dir.path()).unwrap();
        let project = projects.add_project(code.path()).unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        assert!(backups_dir(dir.path())
            .join(&backup.name)
            .join(crate::projects::DATABASE_FILE)
            .is_file());

        // Change the plain store after the backup.
        projects
            .add_note(project.id, "Written after the backup", None)
            .unwrap();
        assert_eq!(projects.notes(project.id).unwrap().len(), 1);
        drop(projects);
        drop(ws);

        restore_backup(dir.path(), &backup.name).unwrap();
        let projects = crate::projects::ProjectStore::open(dir.path()).unwrap();
        assert_eq!(projects.list_projects().unwrap().len(), 1);
        assert!(projects.notes(project.id).unwrap().is_empty());
        // The vault itself still opens with its passphrase.
        vault::unlock(dir.path(), &pass("correct horse battery")).unwrap();
    }

    #[test]
    fn restore_refuses_names_that_are_not_backups() {
        let dir = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        ws.backup(dir.path()).unwrap();
        drop(ws);
        for name in ["", "..", "../..", "123/../..", "999", "replaced-1"] {
            assert!(
                matches!(
                    restore_backup(dir.path(), name),
                    Err(Error::BackupNotFound(_))
                ),
                "{name:?} should be refused"
            );
        }
        // The vault is untouched by the refused attempts.
        vault::unlock(dir.path(), &pass("correct horse battery")).unwrap();
    }
}
