//! Editing a document outside Horus, and saving changes back automatically.
//!
//! An editing session decrypts the current version into a private temporary
//! folder, hands the path to the system's default application, and watches the
//! file. Editors save either in place or by writing a new file and renaming it
//! over the original, so the session compares the file's SHA-256 with the
//! version it started from: a different hash becomes a new version, the same
//! hash changes nothing. Lock files and editor temp files are ignored by only
//! ever looking at the document's own name.
//!
//! # Threat note
//!
//! While a session is open, the document exists unencrypted on disk. External
//! editors may also write recovery or backup copies elsewhere, which Horus
//! cannot see or delete. The folder is mode 0700 and the file mode 0600, and
//! closing a session overwrites the copy with zeros before unlinking it, but a
//! determined reader of the disk while the editor is open can still read it.
//! This goes away when the future Horus editor edits the encrypted store
//! directly.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::filestore::overwrite_then_remove;
use super::DocumentVersion;
use super::Workspace;
use crate::{Error, Result};

/// Prefix of the temporary folder an session creates.
pub const OPEN_DIR_PREFIX: &str = "horus-open-";
/// A session that nobody closes ends by itself after this long.
pub const SESSION_MAX_MS: i64 = 12 * 60 * 60 * 1000;
/// How long a lock file may be missing before the session is closed.
pub const LOCK_GONE_MS: i64 = 10_000;
/// Files an editor leaves beside the document that are not the document.
fn is_editor_side_file(name: &str) -> bool {
    name.ends_with(".tmp")
        || name.ends_with('~')
        || (name.starts_with(".~lock.") && name.ends_with('#'))
        || name.starts_with("~$")
}

fn now_ms() -> i64 {
    crate::door::now_ms()
}

/// Where sessions' folders are made. `$XDG_RUNTIME_DIR` when the desktop has
/// one (it is cleared at logout), otherwise `<data dir>/open/`.
pub fn open_root(data_dir: &Path) -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => data_dir.join("open"),
    }
}

/// What one look at the temporary file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionSync {
    /// The bytes are the same as the version the session started from.
    Unchanged,
    /// A real change became a new version.
    NewVersion(DocumentVersion),
    /// The file is gone and no replacement appeared (for example, "Save as"
    /// somewhere else). The session stays open briefly so a rename can land.
    FileGone,
    /// The document itself was trashed, purged or deleted.
    DocumentGone,
}

/// The temporary copy one editor is working on.
#[derive(Debug)]
pub struct EditingSession {
    pub document_id: Uuid,
    /// The name the editor shows, which is the document's real name.
    pub file_name: String,
    pub folder: PathBuf,
    pub file_path: PathBuf,
    /// The version number the copy started from.
    pub started_from: i64,
    /// SHA-256 of the bytes last synced, so one save makes one version.
    last_sha256: String,
    pub started_at: i64,
    pub last_checked_at: i64,
}

/// A session as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionView {
    pub document_id: Uuid,
    pub file_name: String,
    pub started_at: i64,
    pub last_synced_at: i64,
}

impl EditingSession {
    pub fn view(&self) -> SessionView {
        SessionView {
            document_id: self.document_id,
            file_name: self.file_name.clone(),
            started_at: self.started_at,
            last_synced_at: self.last_checked_at,
        }
    }

    /// Decrypt the current version into a new private folder and return the
    /// session. The caller opens `file_path` with the system application.
    pub fn open(ws: &Workspace, document_id: Uuid, root: &Path) -> Result<Self> {
        let document = ws.document(document_id)?;
        let (version_id, number, sha256) = ws.current_version(document_id)?;
        let name = safe_file_name(&document.name);
        let folder = root.join(format!("{OPEN_DIR_PREFIX}{}", Uuid::now_v7().simple()));
        fs::create_dir_all(&folder)?;
        restrict(&folder, 0o700)?;
        let file_path = folder.join(&name);

        let result = (|| -> Result<()> {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file_path)?;
            restrict(&file_path, 0o600)?;
            // A writer that keeps nothing: the plaintext goes straight from the
            // decrypting reader to the file, one chunk at a time.
            let mut sink = std::io::BufWriter::new(file);
            ws.export_version(&mut sink, document_id, Some(number))?;
            sink.flush()?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&folder);
            return Err(error);
        }
        // `version_id` is fetched so a missing current version fails before a
        // copy exists.
        let _ = version_id;
        let now = now_ms();
        Ok(Self {
            document_id,
            file_name: name,
            folder,
            file_path,
            started_from: number,
            last_sha256: sha256,
            started_at: now,
            last_checked_at: now,
        })
    }

    /// Compare the temporary file with the version last synced. A different
    /// hash becomes exactly one new version; the same hash does nothing.
    pub fn sync(&mut self, ws: &mut Workspace) -> Result<SessionSync> {
        self.last_checked_at = now_ms();
        // The document may have been trashed while the editor was open.
        if ws.document(self.document_id).is_err() {
            return Ok(SessionSync::DocumentGone);
        }
        let metadata = match fs::metadata(&self.file_path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) | Err(_) => return Ok(SessionSync::FileGone),
        };
        if metadata.len() > super::MAX_DOCUMENT_BYTES {
            return Err(Error::Document(format!(
                "that file is larger than {} MB",
                super::MAX_DOCUMENT_BYTES / (1024 * 1024)
            )));
        }
        let sha256 = sha256_file(&self.file_path)?;
        if sha256 == self.last_sha256 {
            return Ok(SessionSync::Unchanged);
        }
        // The file changed. It may still be identical to the document's current
        // version (a save with no edits), which `add_version` handles.
        let created =
            ws.add_version_from_path(self.document_id, &self.file_path, "external_edit")?;
        self.last_sha256 = sha256;
        Ok(match created {
            Some(version) => SessionSync::NewVersion(version),
            None => SessionSync::Unchanged,
        })
    }

    /// Whether the session has run past its hard limit.
    pub fn expired(&self) -> bool {
        now_ms() - self.started_at > SESSION_MAX_MS
    }

    /// Delete the decrypted copy: overwrite its bytes with zeros, remove the
    /// file and every editor side file, then the folder itself.
    pub fn cleanup(&self) {
        overwrite_then_remove(&self.file_path);
        if let Ok(entries) = fs::read_dir(&self.folder) {
            let mut folders = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if name == self.file_name || is_editor_side_file(&name) {
                    overwrite_then_remove(&path);
                }
            }
            for folder in folders {
                let _ = fs::remove_dir_all(folder);
            }
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// The sessions this app has open, so opening the same document twice shows
/// the session that already exists rather than making a second copy.
#[derive(Debug, Default)]
pub struct EditingSessions {
    sessions: HashMap<Uuid, EditingSession>,
}

impl EditingSessions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, document_id: Uuid) -> Option<&EditingSession> {
        self.sessions.get(&document_id)
    }

    pub fn get_mut(&mut self, document_id: Uuid) -> Option<&mut EditingSession> {
        self.sessions.get_mut(&document_id)
    }

    pub fn is_active(&self, document_id: Uuid) -> bool {
        self.sessions.contains_key(&document_id)
    }

    /// Open a session unless one is already working on this document. Returns
    /// the session and whether it is new (the caller only opens the system
    /// application for a new one).
    pub fn open(
        &mut self,
        ws: &Workspace,
        document_id: Uuid,
        root: &Path,
    ) -> Result<(&EditingSession, bool)> {
        if self.sessions.contains_key(&document_id) {
            return Ok((
                self.sessions.get(&document_id).expect("checked above"),
                false,
            ));
        }
        let session = EditingSession::open(ws, document_id, root)?;
        self.sessions.insert(document_id, session);
        Ok((
            self.sessions.get(&document_id).expect("just inserted"),
            true,
        ))
    }

    /// Look at one session's file. `None` when no session is active.
    pub fn sync(&mut self, ws: &mut Workspace, document_id: Uuid) -> Result<Option<SessionSync>> {
        match self.sessions.get_mut(&document_id) {
            None => Ok(None),
            Some(session) => session.sync(ws).map(Some),
        }
    }

    /// All active sessions, for the UI's "Editing in …" state.
    pub fn views(&self) -> Vec<SessionView> {
        let mut views: Vec<SessionView> =
            self.sessions.values().map(EditingSession::view).collect();
        views.sort_by_key(|view| view.started_at);
        views
    }

    /// End one session and remove its temporary copy.
    pub fn finish(&mut self, document_id: Uuid) {
        if let Some(session) = self.sessions.remove(&document_id) {
            session.cleanup();
        }
    }

    /// End every session, at lock or at app exit.
    pub fn stop_all(&mut self) {
        for (_, session) in self.sessions.drain() {
            session.cleanup();
        }
    }
}

/// Remove every temporary folder a previous run left behind. Called at app
/// start: a crash must not leave a decrypted copy on disk.
pub fn cleanup_open_directories(data_dir: &Path) -> usize {
    let mut removed = 0;
    let mut roots = vec![data_dir.join("open"), open_root(data_dir)];
    roots.sort();
    roots.dedup();
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(OPEN_DIR_PREFIX) {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
                removed += 1;
            }
        }
    }
    removed
}

/// A file name safe to create in the temporary folder: no separators, no
/// control characters, bounded, never empty.
fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | '\0') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').trim();
    if cleaned.is_empty() {
        "document".to_owned()
    } else {
        cleaned.chars().take(160).collect()
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Set Unix permissions where the platform has them. Elsewhere the data folder
/// inherits the user's own access rules.
#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

/// A clock for the lock-file rule: the session remembers when the lock first
/// went missing.
#[derive(Debug, Default)]
pub struct LockWatch {
    missing_since: Option<Instant>,
}

impl LockWatch {
    /// Feed the result of looking for the editor's lock file. True means the
    /// lock has been gone long enough to close the session.
    pub fn observe(&mut self, lock_exists: bool) -> bool {
        match (lock_exists, self.missing_since) {
            (true, _) => {
                self.missing_since = None;
                false
            }
            (false, None) => {
                self.missing_since = Some(Instant::now());
                false
            }
            (false, Some(since)) => since.elapsed() >= Duration::from_millis(LOCK_GONE_MS as u64),
        }
    }
}

/// Whether `name` looks like the lock file an editor writes beside a document.
pub fn is_lock_file(name: &str) -> bool {
    (name.starts_with(".~lock.") && name.ends_with('#')) || name.starts_with("~$")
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

    fn import(ws: &mut Workspace, text: &str) -> Uuid {
        ws.import_document(
            &mut std::io::Cursor::new(text.as_bytes().to_vec()),
            "essay.txt",
            None,
        )
        .unwrap()
        .id
    }

    fn versions(ws: &Workspace, id: Uuid) -> usize {
        ws.document_versions(id).unwrap().len()
    }

    #[test]
    fn a_session_decrypts_a_copy_with_the_real_name_and_cleans_it_up() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first words");
        let session = EditingSession::open(&ws, id, runtime.path()).unwrap();
        assert_eq!(session.file_name, "essay.txt");
        assert_eq!(fs::read(&session.file_path).unwrap(), b"first words");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&session.file_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
            let folder_mode = fs::metadata(&session.folder).unwrap().permissions().mode() & 0o777;
            assert_eq!(folder_mode, 0o700);
        }
        let folder = session.folder.clone();
        session.cleanup();
        assert!(!folder.exists());
    }

    #[test]
    fn a_fake_editor_that_writes_in_place_makes_exactly_one_version() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first words");
        let mut session = EditingSession::open(&ws, id, runtime.path()).unwrap();

        // The editor saves in place.
        fs::write(&session.file_path, b"edited words").unwrap();
        assert!(matches!(
            session.sync(&mut ws).unwrap(),
            SessionSync::NewVersion(_)
        ));
        assert_eq!(versions(&ws, id), 2);
        // Looking again without a change creates nothing.
        assert_eq!(session.sync(&mut ws).unwrap(), SessionSync::Unchanged);
        assert_eq!(versions(&ws, id), 2);
        assert_eq!(ws.document(id).unwrap().current_version, 2);
        // An editor temp file is ignored.
        let temp = session.folder.join(format!("{}.tmp", session.file_name));
        fs::write(&temp, b"editor scratch").unwrap();
        assert_eq!(session.sync(&mut ws).unwrap(), SessionSync::Unchanged);
        assert_eq!(versions(&ws, id), 2);
        session.cleanup();
    }

    #[test]
    fn a_fake_editor_that_renames_over_the_original_makes_one_version() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first words");
        let mut session = EditingSession::open(&ws, id, runtime.path()).unwrap();

        let temp = session.folder.join(format!("{}.tmp", session.file_name));
        fs::write(&temp, b"renamed save").unwrap();
        fs::rename(&temp, &session.file_path).unwrap();
        assert!(matches!(
            session.sync(&mut ws).unwrap(),
            SessionSync::NewVersion(_)
        ));
        assert_eq!(versions(&ws, id), 2);
        assert_eq!(session.sync(&mut ws).unwrap(), SessionSync::Unchanged);
        session.cleanup();
    }

    #[test]
    fn a_fake_editor_that_deletes_the_file_is_reported_and_leaves_no_version() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first words");
        let mut session = EditingSession::open(&ws, id, runtime.path()).unwrap();
        fs::remove_file(&session.file_path).unwrap();
        assert_eq!(session.sync(&mut ws).unwrap(), SessionSync::FileGone);
        assert_eq!(versions(&ws, id), 1);
        session.cleanup();
    }

    #[test]
    fn an_identical_save_makes_no_version_even_when_the_mtime_changes() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "same bytes");
        let mut session = EditingSession::open(&ws, id, runtime.path()).unwrap();
        fs::write(&session.file_path, b"same bytes").unwrap();
        assert_eq!(session.sync(&mut ws).unwrap(), SessionSync::Unchanged);
        assert_eq!(versions(&ws, id), 1);
        session.cleanup();
    }

    #[test]
    fn a_second_open_shows_the_first_session() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first");
        let mut sessions = EditingSessions::new();
        let (first, created) = sessions.open(&ws, id, runtime.path()).unwrap();
        let folder = first.folder.clone();
        assert!(created);
        let (again, created) = sessions.open(&ws, id, runtime.path()).unwrap();
        assert!(!created);
        assert_eq!(again.folder, folder);
        assert_eq!(sessions.views().len(), 1);
        sessions.stop_all();
        assert!(!folder.exists());
        assert!(sessions.views().is_empty());
    }

    #[test]
    fn a_long_running_session_expires_and_a_task_can_end_it() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = workspace(dir.path());
        let id = import(&mut ws, "first");
        let mut session = EditingSession::open(&ws, id, runtime.path()).unwrap();
        session.started_at -= SESSION_MAX_MS + 1;
        assert!(session.expired());
        session.cleanup();
    }

    #[test]
    fn stale_folders_are_removed_at_start() {
        let data = tempfile::tempdir().unwrap();
        let open = data.path().join("open");
        fs::create_dir_all(open.join(format!("{OPEN_DIR_PREFIX}stale"))).unwrap();
        fs::write(
            open.join(format!("{OPEN_DIR_PREFIX}stale/leftover.txt")),
            b"plain",
        )
        .unwrap();
        assert_eq!(cleanup_open_directories(data.path()), 1);
        assert!(!open.join(format!("{OPEN_DIR_PREFIX}stale")).exists());
    }

    #[test]
    fn the_lock_watch_waits_and_then_closes() {
        let mut watch = LockWatch::default();
        assert!(!watch.observe(true));
        assert!(!watch.observe(false));
        assert!(!watch.observe(false));
        // Pretend the lock has been missing for longer than the grace period.
        watch.missing_since = Some(Instant::now() - Duration::from_millis(LOCK_GONE_MS as u64 + 1));
        assert!(watch.observe(false));
        // A lock that comes back resets the clock.
        assert!(!watch.observe(true));
        assert!(!watch.observe(false));
        assert!(is_lock_file(".~lock.essay.odt#"));
        assert!(is_lock_file("~$essay.docx"));
        assert!(is_editor_side_file(".~lock.essay.odt#"));
        assert!(!is_lock_file("essay.docx"));
    }
}
