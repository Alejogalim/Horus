//! Backups: dated copies of the vault kept next to it, in `backups/`, and
//! optionally copied to a second folder the owner chooses.
//!
//! A backup is the encrypted database, the header, `projects.db` and the
//! encrypted document store as they were at that moment, so it opens with the
//! passphrase (and recovery key) that were valid then. Nothing in a backup is
//! ever decrypted. They protect against a damaged file or a mistake; a copy in
//! a second folder is what protects against losing the disk.
//!
//! Retention keeps every backup from the last seven days, then the newest
//! backup of each ISO week for the following four weeks. The newest backup and
//! any backup whose verification failed are never deleted. Only directories
//! that look like a Horus backup are considered at all.
//!
//! Each backup is verified once, while the vault is unlocked: the vault
//! database is opened read-only with the vault key and checked with
//! `PRAGMA integrity_check`, `projects.db` with `quick_check`, and every
//! document blob is decrypted chunk by chunk. The result is written beside the
//! backups as `<name>.verified.json`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{now_ms, Workspace};
use crate::store;
use crate::vault::{self, DATABASE_FILE, HEADER_FILE};
use crate::{Error, Result};

pub const BACKUP_DIR: &str = "backups";
/// The subfolder a backup is copied into inside the chosen second folder.
pub const SECOND_BACKUP_SUBDIR: &str = "Horus Backups";
/// A backup made when the newest one is older than this.
pub const BACKUP_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
/// Every backup from this recent is kept.
pub const DAILY_KEPT_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// One backup per ISO week is kept for this long after `DAILY_KEPT_MS`.
pub const WEEKLY_KEPT_MS: i64 = 28 * 24 * 60 * 60 * 1000;
/// How many stored document versions one verification step decrypts.
pub const VERIFY_BATCH: usize = 16;
/// How long one verification step may run before it saves its progress.
pub const VERIFY_STEP_BUDGET: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupInfo {
    /// Folder name inside a backups root: the creation time in Unix ms.
    pub name: String,
    pub created_at: i64,
    pub size_bytes: u64,
}

/// Which of the two locations a backup was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupLocation {
    Local,
    Second,
}

/// One backup and where it lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupEntry {
    pub backup: BackupInfo,
    pub location: BackupLocation,
}

/// The record written beside a backup once it has been checked. `ok` stays
/// `None` while the check is still running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationManifest {
    pub name: String,
    pub created_at: i64,
    /// When the check finished.
    pub finished_at: Option<i64>,
    /// `None` while running, then true or false.
    pub ok: Option<bool>,
    /// What failed, in one short sentence. Never holds content.
    pub failure: Option<String>,
    /// Document versions decrypted so far.
    pub checked_versions: u64,
    /// Document versions the backup holds.
    pub total_versions: u64,
    /// Whether the vault database opened and passed `integrity_check`.
    pub vault_db: bool,
    /// Whether `projects.db` passed `quick_check`. True when there is none.
    pub projects_db: bool,
}

impl VerificationManifest {
    fn started(name: &str, created_at: i64) -> Self {
        Self {
            name: name.to_owned(),
            created_at,
            finished_at: None,
            ok: None,
            failure: None,
            checked_versions: 0,
            total_versions: 0,
            vault_db: false,
            projects_db: false,
        }
    }

    /// A failed check is kept, never deleted automatically.
    fn failed(mut self, failure: impl Into<String>) -> Self {
        self.ok = Some(false);
        self.failure = Some(failure.into());
        self.finished_at = Some(now_ms());
        self
    }

    pub fn is_done(&self) -> bool {
        self.ok.is_some()
    }
}

pub(crate) fn backups_dir(vault_dir: &Path) -> PathBuf {
    vault_dir.join(BACKUP_DIR)
}

/// The folder backups are copied into inside the second location.
pub fn second_backups_root(second: &Path) -> PathBuf {
    second.join(SECOND_BACKUP_SUBDIR)
}

/// The manifest for one backup in a backups root.
pub fn manifest_path(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.verified.json"))
}

/// Read a backup's verification manifest, if there is one.
pub fn read_manifest(root: &Path, name: &str) -> Result<Option<VerificationManifest>> {
    let path = manifest_path(root, name);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let manifest: VerificationManifest = serde_json::from_slice(&bytes)
        .map_err(|error| Error::BackupNotFound(format!("{name}: {error}")))?;
    Ok(Some(manifest))
}

/// Backups in `root`, newest first. A backup is a numeric folder holding both
/// the header and the database; anything else is ignored.
pub fn list_backups_at(root: &Path) -> Result<Vec<BackupInfo>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(created_at) = name.parse::<i64>() else {
            continue;
        };
        if !entry.path().is_dir() {
            continue;
        }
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

/// Backups in `vault_dir`, newest first. Works while the vault is locked.
pub fn list_backups(vault_dir: &Path) -> Result<Vec<BackupInfo>> {
    list_backups_at(&backups_dir(vault_dir))
}

/// Backups in both locations, newest first. A name that exists locally is not
/// listed twice: the copy in the data folder wins.
pub fn list_backups_everywhere(
    vault_dir: &Path,
    second: Option<&Path>,
) -> Result<Vec<BackupEntry>> {
    let local: Vec<BackupEntry> = list_backups_at(&backups_dir(vault_dir))?
        .into_iter()
        .map(|backup| BackupEntry {
            backup,
            location: BackupLocation::Local,
        })
        .collect();
    let seen: std::collections::HashSet<String> = local
        .iter()
        .map(|entry| entry.backup.name.clone())
        .collect();
    let mut all = local;
    if let Some(second) = second {
        for backup in list_backups_at(&second_backups_root(second))? {
            if !seen.contains(&backup.name) {
                all.push(BackupEntry {
                    backup,
                    location: BackupLocation::Second,
                });
            }
        }
    }
    all.sort_by_key(|entry| std::cmp::Reverse(entry.backup.created_at));
    Ok(all)
}

impl Workspace {
    /// Make a backup now, apply retention, and return the new backup.
    pub fn backup(&self, vault_dir: &Path) -> Result<BackupInfo> {
        let info = self.create_backup(vault_dir)?;
        // Retention failures never fail the backup that was just made.
        let _ = apply_retention(&backups_dir(vault_dir), now_ms());
        Ok(info)
    }

    /// Write one backup into `backups/`, built under a temporary name so a
    /// half-written backup is never listed.
    fn create_backup(&self, vault_dir: &Path) -> Result<BackupInfo> {
        let root = backups_dir(vault_dir);
        fs::create_dir_all(&root)?;
        let mut created_at = now_ms();
        while root.join(created_at.to_string()).exists() {
            created_at += 1;
        }
        let name = created_at.to_string();
        let partial = root.join(format!("{name}.partial"));
        fs::create_dir(&partial)?;
        set_private(&partial, true)?;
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
            vault::sync_file(&partial.join(DATABASE_FILE))?;
            set_private(&partial, true)?;
            fs::rename(&partial, root.join(&name))?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }
        let size_bytes = fs::metadata(root.join(&name).join(DATABASE_FILE))?.len();
        Ok(BackupInfo {
            name,
            created_at,
            size_bytes,
        })
    }

    /// Make a backup if the newest one is older than [`BACKUP_INTERVAL_MS`].
    pub fn backup_if_due(&self, vault_dir: &Path) -> Result<Option<BackupInfo>> {
        let newest = list_backups(vault_dir)?.first().map(|b| b.created_at);
        match newest {
            Some(at) if now_ms() - at < BACKUP_INTERVAL_MS => Ok(None),
            _ => self.backup(vault_dir).map(Some),
        }
    }

    /// Verify one backup, in resumable steps. The first step checks the vault
    /// database and `projects.db`; later steps decrypt the document store in
    /// batches and save their progress in the manifest. A finished manifest is
    /// returned unchanged: a backup is verified once.
    pub fn verify_backup_step(
        &self,
        vault_dir: &Path,
        name: &str,
        budget: Duration,
    ) -> Result<VerificationManifest> {
        let root = backups_dir(vault_dir);
        let created_at = valid_backup_name(name)?;
        let backup_dir = root.join(name);
        if !backup_dir.join(DATABASE_FILE).is_file() || !backup_dir.join(HEADER_FILE).is_file() {
            return Err(Error::BackupNotFound(name.to_owned()));
        }
        let mut manifest = match read_manifest(&root, name)? {
            Some(manifest) if manifest.is_done() => return Ok(manifest),
            Some(manifest) => manifest,
            None => VerificationManifest::started(name, created_at),
        };

        if manifest.total_versions == 0 && !manifest.vault_db {
            match verify_databases(&backup_dir, &self.database_key) {
                Ok((total_versions, projects_checked)) => {
                    manifest.total_versions = total_versions;
                    manifest.projects_db = projects_checked;
                    manifest.vault_db = true;
                }
                Err(failure) => {
                    let manifest = manifest.failed(failure);
                    write_manifest(&root, &manifest)?;
                    return Ok(manifest);
                }
            }
        }

        if manifest.checked_versions < manifest.total_versions {
            let before = manifest.checked_versions;
            match verify_blob_batch(
                &backup_dir,
                &self.files_key,
                &self.database_key,
                manifest.checked_versions,
                budget,
            ) {
                Ok(checked) => manifest.checked_versions += checked,
                Err(failure) => {
                    let manifest = manifest.failed(failure);
                    write_manifest(&root, &manifest)?;
                    return Ok(manifest);
                }
            }
            // A page with no rows while versions are still missing would loop
            // forever; report it instead.
            if manifest.checked_versions < manifest.total_versions
                && manifest.checked_versions == before
            {
                let manifest =
                    manifest.failed("the document list ended before every version was checked");
                write_manifest(&root, &manifest)?;
                return Ok(manifest);
            }
        }

        if manifest.checked_versions >= manifest.total_versions {
            manifest.ok = Some(true);
            manifest.finished_at = Some(now_ms());
        }
        write_manifest(&root, &manifest)?;
        Ok(manifest)
    }

    /// Verify a backup from start to finish. Used by tests and by a caller that
    /// can afford to wait; the app steps through it instead.
    pub fn verify_backup(&self, vault_dir: &Path, name: &str) -> Result<VerificationManifest> {
        loop {
            let manifest = self.verify_backup_step(vault_dir, name, VERIFY_STEP_BUDGET)?;
            if manifest.is_done() {
                return Ok(manifest);
            }
        }
    }
}

/// Check the vault database and `projects.db` of a backup. Returns the number
/// of document versions it holds, and whether the projects check ran.
fn verify_databases(
    backup_dir: &Path,
    key: &vault::DatabaseKey,
) -> std::result::Result<(u64, bool), String> {
    let store = store::Store::open_read_only(&backup_dir.join(DATABASE_FILE), key)
        .map_err(|error| format!("the vault database did not open: {error}"))?;
    let report = store
        .integrity_check()
        .map_err(|error| format!("integrity_check failed: {error}"))?;
    if report.iter().any(|line| line != "ok") {
        return Err(format!("integrity_check: {}", report.join("; ")));
    }
    let has_versions: bool = store
        .conn()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master
             WHERE type = 'table' AND name = 'document_versions')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|found| found != 0)
        .map_err(|error| format!("the backup schema could not be read: {error}"))?;
    let total: u64 = if has_versions {
        store
            .conn()
            .query_row("SELECT count(*) FROM document_versions", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|count| count as u64)
            .map_err(|error| format!("document versions could not be counted: {error}"))?
    } else {
        0
    };

    let projects = backup_dir.join(crate::projects::DATABASE_FILE);
    if projects.is_file() {
        let report = store::quick_check_file(&projects)
            .map_err(|error| format!("projects.db could not be checked: {error}"))?;
        if report.iter().any(|line| line != "ok") {
            return Err(format!("projects.db quick_check: {}", report.join("; ")));
        }
    }
    Ok((total, true))
}

/// Decrypt a batch of document blobs from a backup, one chunk at a time. The
/// authentication tag is the check, so no plaintext has to be kept.
fn verify_blob_batch(
    backup_dir: &Path,
    files_key: &vault::FilesKey,
    database_key: &vault::DatabaseKey,
    already_checked: u64,
    budget: Duration,
) -> std::result::Result<u64, String> {
    let root = backup_dir.join(crate::domain::FILES_DIR);
    let store = crate::domain::documents::BlobStore::new(&root, files_key);
    let mut checked = 0u64;
    let started = Instant::now();

    // The version list comes from the backup itself, in a stable order, so a
    // later step can resume with OFFSET.
    let page = read_version_page(
        backup_dir,
        database_key,
        already_checked,
        VERIFY_BATCH as u64,
    )?;
    for (document, version) in page {
        if checked > 0 && started.elapsed() > budget {
            break;
        }
        store
            .read_into(document, version, io::sink())
            .map_err(|error| {
                format!("document {document} version {version} is damaged: {error}")
            })?;
        checked += 1;
    }
    Ok(checked)
}

/// Read one page of document/version ids from a backup database.
fn read_version_page(
    backup_dir: &Path,
    key: &vault::DatabaseKey,
    offset: u64,
    limit: u64,
) -> std::result::Result<Vec<(Uuid, Uuid)>, String> {
    let store = store::Store::open_read_only(&backup_dir.join(DATABASE_FILE), key)
        .map_err(|error| format!("the vault database did not open: {error}"))?;
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT document_id, id FROM document_versions
             ORDER BY document_id, id LIMIT ?1 OFFSET ?2",
        )
        .map_err(|error| format!("document versions could not be read: {error}"))?;
    let rows = stmt
        .query_map([limit as i64, offset as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| format!("document versions could not be read: {error}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| format!("document versions could not be read: {error}"))?;
    rows.into_iter()
        .map(|(document, version)| {
            let document = Uuid::parse_str(&document)
                .map_err(|_| "a stored document id is corrupt".to_owned())?;
            let version = Uuid::parse_str(&version)
                .map_err(|_| "a stored version id is corrupt".to_owned())?;
            Ok((document, version))
        })
        .collect()
}

/// Write a manifest beside the backups: temporary file, fsync, rename, 0600.
fn write_manifest(root: &Path, manifest: &VerificationManifest) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|_| Error::InvalidInput("the verification record could not be encoded".into()))?;
    let path = manifest_path(root, &manifest.name);
    let temp = root.join(format!("{}.verified.tmp", manifest.name));
    fs::write(&temp, &bytes)?;
    set_private(&temp, false)?;
    vault::sync_file(&temp)?;
    fs::rename(&temp, &path)?;
    Ok(())
}

/// Copy one finished backup into the chosen second folder. Returns the folder
/// the copy lives in. An existing copy is never overwritten; the same name
/// already being there counts as success, which makes a retry safe.
pub fn copy_backup_to(second: &Path, vault_dir: &Path, name: &str) -> Result<PathBuf> {
    valid_backup_name(name)?;
    let source = backups_dir(vault_dir).join(name);
    if !source.join(DATABASE_FILE).is_file() || !source.join(HEADER_FILE).is_file() {
        return Err(Error::BackupNotFound(name.to_owned()));
    }
    // The chosen folder must still be there (an unmounted drive is missing,
    // not a place to recreate a tree), so a lost disk fails cleanly.
    if !second.is_dir() {
        return Err(Error::InvalidInput(
            "the second folder is not available".into(),
        ));
    }
    let root = second_backups_root(second);
    fs::create_dir_all(&root)?;
    set_private(&root, true)?;
    let target = root.join(name);
    if target.join(DATABASE_FILE).is_file() && target.join(HEADER_FILE).is_file() {
        return Ok(target);
    }
    if target.exists() {
        return Err(Error::InvalidInput(
            "something that is not a Horus backup already has that name".into(),
        ));
    }
    // A temporary sibling, so a half-copied backup is never mistaken for one.
    let temp = root.join(format!(".{name}.partial-{}", std::process::id()));
    if temp.exists() {
        fs::remove_dir_all(&temp)?;
    }
    let result = (|| -> Result<()> {
        copy_tree(&source, &temp)?;
        // fsync the database and the header before the rename publishes them.
        for file in [DATABASE_FILE.to_owned(), HEADER_FILE.to_owned()] {
            vault::sync_file(&temp.join(&file))?;
        }
        set_private(&temp, true)?;
        fs::rename(&temp, &target)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&temp);
        return Err(error);
    }
    Ok(target)
}

/// Apply the shared retention rule to one backups root. Returns the names that
/// were deleted.
///
/// Kept: the newest backup; every backup from the last seven days; the newest
/// backup of each ISO week in the following four weeks; and any backup whose
/// verification failed or is still running. Everything else is deleted.
pub fn apply_retention(root: &Path, now: i64) -> Result<Vec<String>> {
    let backups = list_backups_at(root)?;
    if backups.len() <= 1 {
        return Ok(Vec::new());
    }
    let newest = backups[0].name.clone();
    let in_weekly_window = |created_at: i64| {
        let age = now - created_at;
        age > DAILY_KEPT_MS && age <= DAILY_KEPT_MS + WEEKLY_KEPT_MS
    };
    // The newest backup of each ISO week in the weekly window.
    let mut weekly_newest: std::collections::HashMap<(i32, u32), (i64, String)> =
        std::collections::HashMap::new();
    for backup in &backups {
        if !in_weekly_window(backup.created_at) {
            continue;
        }
        weekly_newest
            .entry(iso_week(backup.created_at))
            .and_modify(|(at, name)| {
                if backup.created_at > *at {
                    *at = backup.created_at;
                    *name = backup.name.clone();
                }
            })
            .or_insert_with(|| (backup.created_at, backup.name.clone()));
    }
    // Twenty-eight days can straddle five ISO weeks. Keep the four most recent
    // weeks, so "one per week for the following four weeks" is exact.
    let mut weeks: Vec<(i64, String)> = weekly_newest.into_values().collect();
    weeks.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let weekly_kept: std::collections::HashSet<String> =
        weeks.into_iter().take(4).map(|(_, name)| name).collect();

    let mut deleted = Vec::new();
    for backup in &backups {
        if backup.name == newest {
            continue;
        }
        let age = now - backup.created_at;
        let in_daily = age <= DAILY_KEPT_MS;
        let in_weekly = weekly_kept.contains(&backup.name);
        if in_daily || in_weekly {
            continue;
        }
        // A failed or unfinished check protects its backup.
        if let Some(manifest) = read_manifest(root, &backup.name)? {
            if manifest.ok != Some(true) {
                continue;
            }
        }
        let path = root.join(&backup.name);
        match fs::remove_dir_all(&path) {
            Ok(()) => {
                // The record belongs to the backup it described.
                let _ = fs::remove_file(manifest_path(root, &backup.name));
                deleted.push(backup.name.clone());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(deleted)
}

/// Put a backup in place of the current vault. The vault must be locked (no
/// open database). The files being replaced are not deleted: they are moved to
/// `backups/replaced-<time>/`.
pub fn restore_backup(vault_dir: &Path, name: &str) -> Result<()> {
    valid_backup_name(name)?;
    let source = backups_dir(vault_dir).join(name);
    if !source.join(HEADER_FILE).is_file() || !source.join(DATABASE_FILE).is_file() {
        return Err(Error::BackupNotFound(name.to_owned()));
    }

    // Copy first, so a failed copy leaves the current vault untouched.
    let staged_db = vault_dir.join("restore.partial.db");
    let staged_header = vault_dir.join("restore.partial.json");
    let staged = (|| -> Result<()> {
        fs::copy(source.join(DATABASE_FILE), &staged_db)?;
        vault::sync_file(&staged_db)?;
        fs::copy(source.join(HEADER_FILE), &staged_header)?;
        vault::sync_file(&staged_header)?;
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
        vault::sync_file(&staged_projects)?;
    }

    // The encrypted document store is staged too, so a restore brings the
    // files back with the metadata that names them.
    let staged_files = vault_dir.join("restore.partial.files");
    let backup_files = source.join(crate::domain::FILES_DIR);
    if backup_files.is_dir() {
        copy_tree(&backup_files, &staged_files)?;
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
    vault::sync_dir(vault_dir)?;
    Ok(())
}

/// Restore from either location. A backup found only in the second folder is
/// copied into the data folder first, so restore always runs on local files.
pub fn restore_backup_from(vault_dir: &Path, second: Option<&Path>, name: &str) -> Result<()> {
    valid_backup_name(name)?;
    let local = backups_dir(vault_dir).join(name);
    if !local.join(DATABASE_FILE).is_file() {
        if let Some(second) = second {
            copy_backup_from_second(second, vault_dir, name)?;
        }
    }
    restore_backup(vault_dir, name)
}

/// Copy one backup from the second folder into the data folder, replacing a
/// local copy of the same name. This is the explicit choice a person makes in
/// the restore list: the copy they picked is the one that gets used, even if
/// the local copy is damaged. The copy is staged first, so a failed copy leaves
/// the local backup as it was.
pub fn copy_backup_from_second(second: &Path, vault_dir: &Path, name: &str) -> Result<()> {
    valid_backup_name(name)?;
    let source = second_backups_root(second).join(name);
    if !source.join(DATABASE_FILE).is_file() || !source.join(HEADER_FILE).is_file() {
        return Err(Error::BackupNotFound(name.to_owned()));
    }
    let root = backups_dir(vault_dir);
    fs::create_dir_all(&root)?;
    let target = root.join(name);
    let temp = root.join(format!(".{name}.incoming-{}", std::process::id()));
    if temp.exists() {
        fs::remove_dir_all(&temp)?;
    }
    let result = (|| -> Result<()> {
        copy_tree(&source, &temp)?;
        for file in [DATABASE_FILE, HEADER_FILE] {
            vault::sync_file(&temp.join(file))?;
        }
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
        fs::rename(&temp, &target)?;
        // The record described the copy that was just replaced, not this one.
        let _ = fs::remove_file(manifest_path(&root, name));
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&temp);
        return Err(error);
    }
    Ok(())
}

/// Copy a folder tree, creating the destination. Files keep their bytes and
/// their privacy: directories are 0700 and files 0600 on Unix.
pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    // Private before the first byte lands, not only after the copy.
    set_private(to, true)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
            set_private(&target, false)?;
        }
    }
    set_private(to, true)?;
    Ok(())
}

#[cfg(unix)]
fn set_private(path: &Path, dir: bool) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if dir { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_private(_path: &Path, _dir: bool) -> Result<()> {
    Ok(())
}

/// A backup name is its creation time in Unix milliseconds and nothing else.
fn valid_backup_name(name: &str) -> Result<i64> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BackupNotFound(name.to_owned()));
    }
    name.parse::<i64>()
        .map_err(|_| Error::BackupNotFound(name.to_owned()))
}

/// The ISO week (year, week) of a Unix millisecond timestamp. Independent of
/// the local timezone, which a backup age must be.
fn iso_week(ms: i64) -> (i32, u32) {
    let days = ms.div_euclid(86_400_000);
    // 1970-01-01 was a Thursday; Monday-based weekday 0..6.
    let weekday = (days + 3).rem_euclid(7);
    let thursday = days - weekday + 3;
    let year = civil_from_days(thursday).0;
    let jan1 = days_from_civil(year, 1, 1);
    let week = ((thursday - jan1) / 7 + 1) as u32;
    (year, week)
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year } as i64;
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = (year - era * 400) as u64;
    let month_index = if month > 2 { month - 3 } else { month + 9 } as u64;
    let day_of_year = (153 * month_index + 2) / 5 + day as u64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era as i64 - 719_468
}

/// The civil date for days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = (days - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    ((year + if month <= 2 { 1 } else { 0 }) as i32, month, day)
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

    /// A folder that looks like a finished backup of `name`.
    fn fake_backup(root: &Path, name: &str) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(HEADER_FILE), b"{}").unwrap();
        fs::write(dir.join(DATABASE_FILE), b"db").unwrap();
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
    fn a_fresh_backup_is_not_repeated_within_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        assert!(list_backups(dir.path()).unwrap().is_empty());
        assert!(ws.backup_if_due(dir.path()).unwrap().is_some());
        assert!(ws.backup_if_due(dir.path()).unwrap().is_none());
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

    #[test]
    fn a_new_backup_is_verified_once_and_the_manifest_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        ws.import_document(
            &mut std::io::Cursor::new(b"verified document bytes".to_vec()),
            "notes.txt",
            None,
        )
        .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        let manifest = ws.verify_backup(dir.path(), &backup.name).unwrap();
        assert_eq!(manifest.ok, Some(true), "{manifest:?}");
        assert!(manifest.vault_db);
        assert!(manifest.projects_db);
        assert!(manifest.total_versions >= 1);
        assert_eq!(manifest.checked_versions, manifest.total_versions);
        assert!(manifest_path(&backups_dir(dir.path()), &backup.name).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = manifest_path(&backups_dir(dir.path()), &backup.name);
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600,
                "the verification record is private"
            );
        }
        // A finished manifest is returned unchanged, not checked again.
        let again = ws.verify_backup(dir.path(), &backup.name).unwrap();
        assert_eq!(again, manifest);
    }

    #[test]
    fn verification_notices_a_damaged_vault_database() {
        let dir = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        let backup = ws.backup(dir.path()).unwrap();
        let path = backups_dir(dir.path())
            .join(&backup.name)
            .join(DATABASE_FILE);
        let mut bytes = fs::read(&path).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        fs::write(&path, bytes).unwrap();
        let manifest = ws.verify_backup(dir.path(), &backup.name).unwrap();
        assert_eq!(manifest.ok, Some(false), "{manifest:?}");
        assert!(manifest.failure.is_some());
        // A failed backup is kept.
        assert!(backups_dir(dir.path()).join(&backup.name).exists());
    }

    #[test]
    fn verification_notices_a_damaged_document_blob() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        ws.import_document(
            &mut std::io::Cursor::new(vec![7u8; 2048]),
            "notes.bin",
            None,
        )
        .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        // Flip one byte in the single stored blob.
        let files = backups_dir(dir.path())
            .join(&backup.name)
            .join(crate::domain::FILES_DIR);
        let mut stack = vec![files];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("hrs") {
                    let mut bytes = fs::read(&path).unwrap();
                    let last = bytes.len() - 1;
                    bytes[last] ^= 1;
                    fs::write(&path, bytes).unwrap();
                }
            }
        }
        let manifest = ws.verify_backup(dir.path(), &backup.name).unwrap();
        assert_eq!(manifest.ok, Some(false), "{manifest:?}");
    }

    #[test]
    fn a_second_folder_gets_a_copy_that_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        let backup = ws.backup(dir.path()).unwrap();
        let copied = copy_backup_to(second.path(), dir.path(), &backup.name).unwrap();
        assert!(copied.join(DATABASE_FILE).is_file());
        assert!(copied.join(HEADER_FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&copied), 0o700, "the copy's folder is private");
            assert_eq!(
                mode(&copied.join(DATABASE_FILE)),
                0o600,
                "the copy's files are private"
            );
        }
        assert_eq!(
            list_backups_everywhere(dir.path(), Some(second.path()))
                .unwrap()
                .len(),
            1,
            "the same name is not listed twice"
        );
        // A retry sees the existing copy and does not replace it.
        fs::write(copied.join("marker"), b"do not overwrite").unwrap();
        copy_backup_to(second.path(), dir.path(), &backup.name).unwrap();
        assert_eq!(
            fs::read(copied.join("marker")).unwrap(),
            b"do not overwrite"
        );
    }

    #[test]
    fn a_missing_second_folder_fails_the_copy_but_not_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let ws = create(dir.path());
        let backup = ws.backup(dir.path()).unwrap();
        let missing = dir.path().join("no-such-drive");
        assert!(copy_backup_to(&missing, dir.path(), &backup.name).is_err());
        // The local backup is still there and listed.
        assert_eq!(list_backups(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn restore_can_come_from_the_second_folder() {
        let dir = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        ws.create_page("From the second folder", None, None)
            .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        copy_backup_to(second.path(), dir.path(), &backup.name).unwrap();
        // Remove the local copy, so only the second folder has it.
        fs::remove_dir_all(backups_dir(dir.path()).join(&backup.name)).unwrap();
        drop(ws);
        restore_backup_from(dir.path(), Some(second.path()), &backup.name).unwrap();
        let ws =
            Workspace::open(vault::unlock(dir.path(), &pass("correct horse battery")).unwrap())
                .unwrap();
        assert_eq!(titles(&ws), ["From the second folder"]);
        // The backup now also lives in the data folder.
        assert!(backups_dir(dir.path()).join(&backup.name).exists());
    }

    #[test]
    fn an_explicit_second_restore_replaces_a_damaged_local_copy() {
        let dir = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        ws.create_page("Only the good copy has this", None, None)
            .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        copy_backup_to(second.path(), dir.path(), &backup.name).unwrap();
        // Damage the local copy: the person picks the second folder's copy.
        let local_db = backups_dir(dir.path())
            .join(&backup.name)
            .join(DATABASE_FILE);
        let mut bytes = fs::read(&local_db).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        fs::write(&local_db, bytes).unwrap();
        drop(ws);

        copy_backup_from_second(second.path(), dir.path(), &backup.name).unwrap();
        restore_backup(dir.path(), &backup.name).unwrap();
        let ws =
            Workspace::open(vault::unlock(dir.path(), &pass("correct horse battery")).unwrap())
                .unwrap();
        assert_eq!(titles(&ws), ["Only the good copy has this"]);
    }

    #[test]
    fn retention_keeps_a_week_daily_then_one_per_week_and_never_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("backups");
        fs::create_dir_all(&root).unwrap();
        let day = 24 * 60 * 60 * 1000i64;
        let now = 1_760_000_000_000i64;
        // One backup a day for 60 days.
        let mut names = Vec::new();
        for days_ago in (0..60).rev() {
            let at = now - days_ago * day;
            let name = at.to_string();
            fake_backup(&root, &name);
            // Mark them verified so retention is free to delete them.
            write_manifest(
                &root,
                &VerificationManifest {
                    ok: Some(true),
                    ..VerificationManifest::started(&name, at)
                },
            )
            .unwrap();
            names.push(name);
        }
        let deleted = apply_retention(&root, now).unwrap();
        let left: Vec<String> = list_backups_at(&root)
            .unwrap()
            .into_iter()
            .map(|b| b.name)
            .collect();
        assert!(!deleted.is_empty());
        // Every one of the last 8 days is present (the newest is 0 days old).
        for name in names.iter().rev().take(8) {
            assert!(left.contains(name), "{name} should have been kept");
        }
        // The newest backup is never deleted.
        assert!(left.contains(names.last().unwrap()));
        // Nothing older than 35 days is left.
        for name in &names {
            let at = name.parse::<i64>().unwrap();
            if now - at > DAILY_KEPT_MS + WEEKLY_KEPT_MS {
                assert!(!left.contains(name), "{name} is older than 35 days");
            }
        }
        // One backup per ISO week in the weekly window.
        let mut weeks = std::collections::HashSet::new();
        for name in &left {
            let at = name.parse::<i64>().unwrap();
            let age = now - at;
            if age > DAILY_KEPT_MS && age <= DAILY_KEPT_MS + WEEKLY_KEPT_MS {
                assert!(weeks.insert(iso_week(at)), "two backups in one week");
            }
        }
        assert_eq!(weeks.len(), 4, "four weekly backups are kept");
    }

    #[test]
    fn retention_never_touches_a_failed_backup_or_anything_else() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("backups");
        fs::create_dir_all(&root).unwrap();
        let day = 24 * 60 * 60 * 1000i64;
        let now = 1_760_000_000_000i64;
        let old = (now - 50 * day).to_string();
        let newest = now.to_string();
        fake_backup(&root, &old);
        fake_backup(&root, &newest);
        // The old backup failed its check: keep it.
        write_manifest(
            &root,
            &VerificationManifest {
                ok: Some(false),
                failure: Some("damaged".into()),
                ..VerificationManifest::started(&old, now - 50 * day)
            },
        )
        .unwrap();
        // Not a backup at all: a document, a folder with the wrong shape.
        fs::write(root.join("notes.txt"), b"keep me").unwrap();
        fs::create_dir_all(root.join("1234567890123")).unwrap();
        let deleted = apply_retention(&root, now).unwrap();
        assert!(!deleted.contains(&old));
        assert!(root.join(&old).exists());
        assert!(root.join("notes.txt").exists());
        assert!(root.join("1234567890123").exists());
        assert!(root.join(&newest).exists());
    }

    #[test]
    fn iso_weeks_match_known_dates() {
        // 2024-01-01 is a Monday in ISO week 2024-W01.
        assert_eq!(
            iso_week(days_from_civil(2024, 1, 1) * 86_400_000),
            (2024, 1)
        );
        // 2023-12-31 (Sunday) belongs to 2023-W52.
        assert_eq!(
            iso_week(days_from_civil(2023, 12, 31) * 86_400_000),
            (2023, 52)
        );
        // 2021-01-01 (Friday) belongs to 2020-W53.
        assert_eq!(
            iso_week(days_from_civil(2021, 1, 1) * 86_400_000),
            (2020, 53)
        );
        // A round trip through both date algorithms.
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 11, 14)] {
            let days = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(days), (y, m, d));
        }
    }

    #[test]
    fn a_backup_never_contains_the_connector_session() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("connectors").join("vklass").join("session");
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("storage_state.json"), br#"{"cookies":[]}"#).unwrap();
        let ws = create(dir.path());
        let backup = ws.backup(dir.path()).unwrap();

        let mut stack = vec![backups_dir(dir.path()).join(&backup.name)];
        while let Some(current) = stack.pop() {
            for entry in fs::read_dir(&current).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                assert_ne!(
                    path.file_name().and_then(|name| name.to_str()),
                    Some("storage_state.json"),
                    "the browser session must not reach a backup"
                );
                let relative = path.strip_prefix(dir.path()).unwrap();
                assert!(
                    !relative.starts_with("connectors"),
                    "{} is outside the backup's scope",
                    relative.display()
                );
            }
        }
    }

    #[test]
    fn a_backup_carries_the_documents_and_restoring_brings_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = create(dir.path());
        let document = ws
            .import_document(
                &mut std::io::Cursor::new(b"before the backup".to_vec()),
                "kept.txt",
                None,
            )
            .unwrap();
        let backup = ws.backup(dir.path()).unwrap();
        assert!(backups_dir(dir.path())
            .join(&backup.name)
            .join(crate::domain::FILES_DIR)
            .is_dir());
        drop(ws);
        restore_backup(dir.path(), &backup.name).unwrap();
        let ws =
            Workspace::open(vault::unlock(dir.path(), &pass("correct horse battery")).unwrap())
                .unwrap();
        let mut bytes = Vec::new();
        ws.export_current(&mut bytes, document.id, None).unwrap();
        assert_eq!(bytes, b"before the backup");
    }
}
