//! Thin IPC layer: parse input, call `horus-core`, map the result.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use horus_core::domain::{FileEntry, PageState, PageSummary, ProjectSummary, Workspace};
use horus_core::vault;
use secrecy::SecretString;
use serde::Serialize;
use specta::Type;
use tauri::State;
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::error::{ErrorCode, IpcError};
use crate::session::{Begin, Busy, Session};

type IpcResult<T> = Result<T, IpcError>;

/// Lock status lives in `session`: it holds the open workspace only while
/// unlocked, so while locked no data command can reach anything.
pub struct AppState {
    data_dir: PathBuf,
    session: Session<Workspace>,
    /// Set while a window close waits for the webview to save its edits.
    pub close_pending: AtomicBool,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            session: Session::new(),
            close_pending: AtomicBool::new(false),
        }
    }

    /// Run `f` against the unlocked workspace, or fail with `Locked`.
    fn with_workspace<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        match self.session.with(f) {
            Some(result) => Ok(result?),
            None => Err(IpcError::locked()),
        }
    }

    /// Shared by create and unlock: serialised, and cancelled by `lock`.
    async fn open_session(
        &self,
        already_unlocked: impl FnOnce() -> IpcResult<()>,
        open: impl FnOnce(PathBuf) -> horus_core::Result<Workspace> + Send + 'static,
    ) -> IpcResult<()> {
        let ticket = match self.session.begin() {
            Err(Busy) => {
                return Err(IpcError::new(
                    ErrorCode::Busy,
                    "another unlock is in progress",
                ))
            }
            Ok((Begin::AlreadyUnlocked, _)) => return already_unlocked(),
            Ok((Begin::Started, Some(ticket))) => ticket,
            Ok((Begin::Started, None)) => return Err(IpcError::internal()),
        };
        let dir = self.data_dir.clone();
        // Argon2 is deliberately slow: keep it off the async worker threads.
        let joined = tauri::async_runtime::spawn_blocking(move || open(dir)).await;
        let (workspace, error) = match joined {
            Ok(Ok(ws)) => (Some(ws), None),
            Ok(Err(e)) => (None, Some(IpcError::from(e))),
            Err(_) => (None, Some(IpcError::internal())),
        };
        let had_workspace = workspace.is_some();
        let stored = self.session.finish(ticket, workspace);
        match (stored, error) {
            (true, _) => Ok(()),
            (false, Some(e)) => Err(e),
            // Opened fine but a lock arrived meanwhile: the lock wins.
            (false, None) if had_workspace => Err(IpcError::locked()),
            (false, None) => Err(IpcError::internal()),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VaultStatus {
    NoVault,
    Locked,
    Unlocked,
}

#[derive(Debug, Serialize, Type)]
pub struct PageDto {
    pub id: String,
    pub title: String,
    /// Unix milliseconds.
    pub created_at: f64,
    /// Unix milliseconds.
    pub updated_at: f64,
    pub pinned: bool,
    pub project_id: Option<String>,
    /// Unix milliseconds; set while the page is in the trash.
    pub deleted_at: Option<f64>,
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    /// The folder on this device, if one is linked.
    pub path: Option<String>,
    /// Whether that folder exists right now.
    pub available: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct FileEntryDto {
    pub name: String,
    /// Relative to the project folder, `/` separated.
    pub rel_path: String,
    pub is_dir: bool,
}

impl From<ProjectSummary> for ProjectDto {
    fn from(p: ProjectSummary) -> Self {
        Self {
            id: p.id.to_string(),
            name: p.name,
            path: p.path,
            available: p.available,
        }
    }
}

impl From<FileEntry> for FileEntryDto {
    fn from(e: FileEntry) -> Self {
        Self {
            name: e.name,
            rel_path: e.rel_path,
            is_dir: e.is_dir,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct PageStateDto {
    pub page: PageDto,
    /// Full Yjs state, base64 (standard alphabet).
    pub state: String,
}

impl From<PageSummary> for PageDto {
    fn from(p: PageSummary) -> Self {
        Self {
            id: p.id.to_string(),
            title: p.title,
            // Millisecond timestamps are far below 2^53, so this is exact.
            created_at: p.created_at as f64,
            updated_at: p.updated_at as f64,
            pinned: p.pinned,
            project_id: p.project_id.map(|id| id.to_string()),
            deleted_at: p.deleted_at.map(|ms| ms as f64),
        }
    }
}

impl From<PageState> for PageStateDto {
    fn from(s: PageState) -> Self {
        Self {
            page: s.page.into(),
            state: B64.encode(s.state),
        }
    }
}

fn parse_page_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid page id"))
}

fn parse_project_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid project id"))
}

impl AppState {
    /// Run `f` on one page. Lock status is checked before the input is looked at.
    fn with_page<T>(
        &self,
        page_id: &str,
        f: impl FnOnce(&mut Workspace, Uuid) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        self.with_workspace(|_| Ok(()))?;
        let id = parse_page_id(page_id)?;
        self.with_workspace(|ws| f(ws, id))
    }
}

fn vault_status_of(state: &AppState) -> IpcResult<VaultStatus> {
    if state.session.is_unlocked() {
        Ok(VaultStatus::Unlocked)
    } else if vault::exists(&state.data_dir) {
        Ok(VaultStatus::Locked)
    } else {
        Ok(VaultStatus::NoVault)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn vault_status(state: State<'_, AppState>) -> IpcResult<VaultStatus> {
    vault_status_of(&state)
}

/// Create the vault and leave it unlocked.
#[tauri::command]
#[specta::specta]
pub async fn vault_create(state: State<'_, AppState>, passphrase: String) -> IpcResult<()> {
    let passphrase = SecretString::from(passphrase);
    state
        .open_session(
            || Err(horus_core::Error::VaultExists.into()),
            move |dir| Workspace::create(&dir, &passphrase),
        )
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn vault_unlock(state: State<'_, AppState>, passphrase: String) -> IpcResult<()> {
    let passphrase = SecretString::from(passphrase);
    state
        .open_session(
            || Ok(()),
            move |dir| Workspace::open(vault::unlock(&dir, &passphrase)?),
        )
        .await
}

/// Drop the workspace: closes the database and zeroes the keys. Also cancels
/// an unlock still in flight. The webview reloads itself afterwards.
#[tauri::command]
#[specta::specta]
pub async fn vault_lock(state: State<'_, AppState>) -> IpcResult<()> {
    state.session.lock();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn page_list(state: State<'_, AppState>) -> IpcResult<Vec<PageDto>> {
    state.with_workspace(|ws| Ok(ws.list_pages()?.into_iter().map(PageDto::from).collect()))
}

#[tauri::command]
#[specta::specta]
pub async fn page_create(
    state: State<'_, AppState>,
    title: String,
    project_id: Option<String>,
) -> IpcResult<PageDto> {
    state.with_workspace(|_| Ok(()))?;
    let project = project_id.as_deref().map(parse_project_id).transpose()?;
    state.with_workspace(|ws| Ok(ws.create_page(&title, project)?.into()))
}

#[tauri::command]
#[specta::specta]
pub async fn page_rename(
    state: State<'_, AppState>,
    page_id: String,
    title: String,
) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.rename_page(id, &title))
}

#[tauri::command]
#[specta::specta]
pub async fn page_set_pinned(
    state: State<'_, AppState>,
    page_id: String,
    pinned: bool,
) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.set_page_pinned(id, pinned))
}

/// Move a page to the trash; it can be restored for 30 days.
#[tauri::command]
#[specta::specta]
pub async fn page_trash(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.trash_page(id))
}

#[tauri::command]
#[specta::specta]
pub async fn page_restore(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.restore_page(id))
}

/// Remove a trashed page's content for good.
#[tauri::command]
#[specta::specta]
pub async fn page_purge(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_page(&page_id, |ws, id| ws.purge_page(id))
}

#[tauri::command]
#[specta::specta]
pub async fn page_trash_list(state: State<'_, AppState>) -> IpcResult<Vec<PageDto>> {
    state.with_workspace(|ws| Ok(ws.list_trash()?.into_iter().map(PageDto::from).collect()))
}

#[tauri::command]
#[specta::specta]
pub async fn project_list(state: State<'_, AppState>) -> IpcResult<Vec<ProjectDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_projects()?
            .into_iter()
            .map(ProjectDto::from)
            .collect())
    })
}

/// Ask the user for a folder with the system's own dialog and add it as a
/// project. The webview never supplies a path, so a compromised page cannot
/// point Horus at an arbitrary folder. Returns `None` if the dialog was
/// cancelled.
#[tauri::command]
#[specta::specta]
pub async fn project_add(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> IpcResult<Option<ProjectDto>> {
    state.with_workspace(|_| Ok(()))?;
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    state.with_workspace(|ws| Ok(Some(ws.add_project(&folder)?.into())))
}

async fn pick_folder(app: tauri::AppHandle) -> IpcResult<Option<PathBuf>> {
    // Debug builds can skip the dialog, so the flow can be tested unattended.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("HORUS_PICK_FOLDER") {
        return Ok(Some(dir.into()));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a project folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| IpcError::internal())?;
    match picked {
        None => Ok(None),
        Some(folder) => folder
            .into_path()
            .map(Some)
            .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a local folder")),
    }
}

/// Remove a project from Horus. Nothing on disk is touched.
#[tauri::command]
#[specta::specta]
pub async fn project_remove(state: State<'_, AppState>, project_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    state.with_workspace(|ws| ws.remove_project(id))
}

/// The contents of one folder of a project ("" is the project folder itself).
#[tauri::command]
#[specta::specta]
pub async fn project_entries(
    state: State<'_, AppState>,
    project_id: String,
    rel_dir: String,
) -> IpcResult<Vec<FileEntryDto>> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_project_id(&project_id)?;
    state.with_workspace(|ws| {
        Ok(ws
            .project_entries(id, &rel_dir)?
            .into_iter()
            .map(FileEntryDto::from)
            .collect())
    })
}

/// Where the vault lives on this device, so the user can see and back it up.
#[tauri::command]
#[specta::specta]
pub async fn vault_location(state: State<'_, AppState>) -> IpcResult<String> {
    Ok(state.data_dir.to_string_lossy().into_owned())
}

#[tauri::command]
#[specta::specta]
pub async fn page_load(state: State<'_, AppState>, page_id: String) -> IpcResult<PageStateDto> {
    // Check lock status before looking at the input.
    let id = {
        state.with_workspace(|_| Ok(()))?;
        parse_page_id(&page_id)?
    };
    state.with_workspace(|ws| Ok(ws.load_page(id)?.into()))
}

/// Append one Yjs update (base64) to a page.
#[tauri::command]
#[specta::specta]
pub async fn page_append_update(
    state: State<'_, AppState>,
    page_id: String,
    update: String,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    let bytes = B64
        .decode(update)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "update is not valid base64"))?;
    state.with_workspace(|ws| ws.append_update(id, &bytes))
}

/// Called when the editor for a page closes, after its edits were saved:
/// folds the page's pending updates into the compacted state.
#[tauri::command]
#[specta::specta]
pub async fn page_close(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    state.with_workspace(|ws| ws.compact_page(id))
}

/// The webview's answer to a window close request: `saved` is false if its
/// edits could not be saved, in which case the window stays open.
#[tauri::command]
#[specta::specta]
pub async fn app_close_ready(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
    saved: bool,
) -> IpcResult<()> {
    state.close_pending.store(false, Ordering::SeqCst);
    if saved {
        window.destroy().map_err(|_| IpcError::internal())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_state_rejects_data_access() {
        let state = AppState::new(PathBuf::from("/nonexistent"));
        let err = state.with_workspace(|ws| ws.list_pages()).unwrap_err();
        assert_eq!(err.code, ErrorCode::Locked);
        assert!(matches!(
            vault_status_of(&state).unwrap(),
            VaultStatus::NoVault
        ));
    }

    #[test]
    fn error_codes_are_stable_strings() {
        let json = serde_json::to_string(&IpcError::locked()).unwrap();
        assert_eq!(json, r#"{"code":"locked","message":"the vault is locked"}"#);
        let wrong = IpcError::from(horus_core::Error::WrongPassphrase);
        assert_eq!(wrong.code, ErrorCode::WrongPassphrase);
    }
}
