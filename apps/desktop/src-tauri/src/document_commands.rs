//! Documents commands: the encrypted file store, previews, versions and the
//! outside-editor session.
//!
//! Kept in its own module so the feature merges cleanly. The webview never
//! sends or receives a file path: imports and exports use native dialogs in
//! Rust, and a dropped file arrives from Tauri's own drag-drop event. Bytes for
//! a preview come back as base64, never as a path to the store.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use horus_core::domain::{
    extract_document_text, open_root, DocumentFolder, DocumentHit, DocumentSemanticHit,
    DocumentSummary, DocumentVersion, LockWatch, SessionSync, TablePreview,
};
use serde::Serialize;
use specta::Type;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::commands::{open_with_system, AppState};
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

/// How often a session looks at its file even when the watcher says nothing.
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// How long to wait after an editor event before reading the file, so a save
/// that is still being written is not read half-done.
const DEBOUNCE: Duration = Duration::from_millis(1000);

#[derive(Debug, Serialize, Type)]
pub struct DocumentDto {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub mime: String,
    pub size: f64,
    pub current_version: f64,
    pub folder_id: Option<String>,
    pub private: bool,
    pub created_at: f64,
    pub updated_at: f64,
    pub deleted_at: Option<f64>,
    pub tags: Vec<String>,
    /// `pdf`, `html`, `table`, `image` or `none`.
    pub preview: String,
    pub opens_externally: bool,
}

impl From<DocumentSummary> for DocumentDto {
    fn from(document: DocumentSummary) -> Self {
        Self {
            id: document.id.to_string(),
            name: document.name,
            kind: document.kind,
            mime: document.mime,
            size: document.size as f64,
            current_version: document.current_version as f64,
            folder_id: document.folder_id.map(|id| id.to_string()),
            private: document.private,
            created_at: document.created_at as f64,
            updated_at: document.updated_at as f64,
            deleted_at: document.deleted_at.map(|ms| ms as f64),
            tags: document.tags,
            preview: document.preview.to_owned(),
            opens_externally: document.opens_externally,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct DocumentVersionDto {
    pub id: String,
    pub number: f64,
    pub size: f64,
    pub sha256: String,
    pub created_at: f64,
    pub source: String,
}

impl From<DocumentVersion> for DocumentVersionDto {
    fn from(version: DocumentVersion) -> Self {
        Self {
            id: version.id.to_string(),
            number: version.number as f64,
            size: version.size as f64,
            sha256: version.sha256,
            created_at: version.created_at as f64,
            source: version.source,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct DocumentFolderDto {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub position: String,
    pub created_at: f64,
    pub updated_at: f64,
}

impl From<DocumentFolder> for DocumentFolderDto {
    fn from(folder: DocumentFolder) -> Self {
        Self {
            id: folder.id.to_string(),
            name: folder.name,
            parent_id: folder.parent_id.map(|id| id.to_string()),
            position: folder.position,
            created_at: folder.created_at as f64,
            updated_at: folder.updated_at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct DocumentHitDto {
    pub document: DocumentDto,
    pub snippet: String,
}

#[derive(Debug, Serialize, Type)]
pub struct DocumentSemanticHitDto {
    pub document: DocumentDto,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct DocumentPreviewBytesDto {
    pub mime: String,
    /// Base64 of the decrypted bytes. Never a path.
    pub data: String,
}

#[derive(Debug, Serialize, Type)]
pub struct TableSheetDto {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub total_rows: f64,
    pub total_columns: f64,
    pub truncated: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct TablePreviewDto {
    pub sheets: Vec<TableSheetDto>,
    pub note: Option<String>,
}

impl From<TablePreview> for TablePreviewDto {
    fn from(preview: TablePreview) -> Self {
        Self {
            sheets: preview
                .sheets
                .into_iter()
                .map(|sheet| TableSheetDto {
                    name: sheet.name,
                    rows: sheet.rows,
                    total_rows: sheet.total_rows as f64,
                    total_columns: sheet.total_columns as f64,
                    truncated: sheet.truncated,
                })
                .collect(),
            note: preview.note,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct SessionDto {
    pub document_id: String,
    pub file_name: String,
    pub started_at: f64,
    pub last_synced_at: f64,
    /// True when a session for this document was already open.
    pub reused: bool,
}

fn parse_document_id(raw: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(raw).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid document id"))
}

fn optional_id(raw: Option<String>) -> IpcResult<Option<Uuid>> {
    raw.as_deref().map(parse_document_id).transpose()
}

#[tauri::command]
#[specta::specta]
pub async fn document_list(
    state: tauri::State<'_, AppState>,
    folder_id: Option<String>,
) -> IpcResult<Vec<DocumentDto>> {
    let folder = optional_id(folder_id)?;
    state.with_workspace(|ws| {
        let documents = match folder {
            Some(folder) => ws.list_documents(Some(folder))?,
            None => ws.all_documents()?,
        };
        Ok(documents.into_iter().map(DocumentDto::from).collect())
    })
}

/// Every live document, for the command palette and the editor's `[[` menu.
#[tauri::command]
#[specta::specta]
pub async fn document_all(state: tauri::State<'_, AppState>) -> IpcResult<Vec<DocumentDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .all_documents()?
            .into_iter()
            .map(DocumentDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn document_folder_list(
    state: tauri::State<'_, AppState>,
) -> IpcResult<Vec<DocumentFolderDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .document_folders()?
            .into_iter()
            .map(DocumentFolderDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn document_create_folder(
    state: tauri::State<'_, AppState>,
    name: String,
    parent_id: Option<String>,
) -> IpcResult<DocumentFolderDto> {
    let parent = optional_id(parent_id)?;
    let created = state.with_workspace(|ws| ws.create_document_folder(&name, parent))?;
    state.notify_document_changed();
    Ok(created.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_rename_folder(
    state: tauri::State<'_, AppState>,
    folder_id: String,
    name: String,
) -> IpcResult<()> {
    let id = parse_document_id(&folder_id)?;
    state.with_workspace(|ws| ws.rename_document_folder(id, &name))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_move_folder(
    state: tauri::State<'_, AppState>,
    folder_id: String,
    parent_id: Option<String>,
) -> IpcResult<()> {
    let id = parse_document_id(&folder_id)?;
    let parent = optional_id(parent_id)?;
    state.with_workspace(|ws| ws.move_document_folder(id, parent))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_delete_folder(
    state: tauri::State<'_, AppState>,
    folder_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&folder_id)?;
    state.with_workspace(|ws| ws.delete_document_folder(id))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_get(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| Ok(ws.document(id)?.into()))
}

/// Choose a file with the system dialog and import it. Resolves to null when
/// the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn document_import(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    folder_id: Option<String>,
) -> IpcResult<Option<DocumentDto>> {
    state.with_workspace(|_| Ok(()))?;
    let folder = optional_id(folder_id)?;
    let Some(path) = pick_file(app.clone()).await? else {
        return Ok(None);
    };
    let handle = app.clone();
    let imported = tauri::async_runtime::spawn_blocking(move || {
        handle
            .state::<AppState>()
            .with_workspace(|ws| ws.import_path(&path, folder))
    })
    .await
    .map_err(|_| IpcError::internal())??;
    state.notify_document_changed();
    Ok(Some(imported.into()))
}

/// Write one version's original bytes where the system save dialog points.
/// Resolves to false when the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn document_export(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    document_id: String,
    version: Option<f64>,
) -> IpcResult<bool> {
    let id = parse_document_id(&document_id)?;
    let (name, version_number) = {
        let name = state.with_workspace(|ws| Ok(ws.document(id)?.name))?;
        (name, version.map(|number| number as i64))
    };
    let Some(path) = pick_save_path(app.clone(), &name).await? else {
        return Ok(false);
    };
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let file = std::fs::File::create(&path).map_err(|_| {
            IpcError::new(
                ErrorCode::Unavailable,
                "the file could not be written there",
            )
        })?;
        let mut writer = std::io::BufWriter::new(file);
        state.with_workspace(|ws| ws.export_version(&mut writer, id, version_number))?;
        Ok::<(), IpcError>(())
    })
    .await
    .map_err(|_| IpcError::internal())??;
    Ok(true)
}

#[tauri::command]
#[specta::specta]
pub async fn document_rename(
    state: tauri::State<'_, AppState>,
    document_id: String,
    name: String,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    let document = state.with_workspace(|ws| ws.rename_document(id, &name))?;
    state.notify_document_changed();
    Ok(document.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_move(
    state: tauri::State<'_, AppState>,
    document_id: String,
    folder_id: Option<String>,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    let folder = optional_id(folder_id)?;
    let document = state.with_workspace(|ws| ws.move_document(id, folder))?;
    state.notify_document_changed();
    Ok(document.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_set_private(
    state: tauri::State<'_, AppState>,
    document_id: String,
    is_private: bool,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    let document = state.with_workspace(|ws| ws.set_document_private(id, is_private))?;
    state.notify_document_changed();
    Ok(document.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_tag(
    state: tauri::State<'_, AppState>,
    document_id: String,
    tag: String,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    let document = state.with_workspace(|ws| ws.tag_document(id, &tag))?;
    state.notify_document_changed();
    Ok(document.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_untag(
    state: tauri::State<'_, AppState>,
    document_id: String,
    tag: String,
) -> IpcResult<DocumentDto> {
    let id = parse_document_id(&document_id)?;
    let document = state.with_workspace(|ws| ws.untag_document(id, &tag))?;
    state.notify_document_changed();
    Ok(document.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_trash(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| ws.trash_document(id))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_restore(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| ws.restore_document(id))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_purge(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| ws.purge_document(id))?;
    state.notify_document_changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_trash_list(state: tauri::State<'_, AppState>) -> IpcResult<Vec<DocumentDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_document_trash()?
            .into_iter()
            .map(DocumentDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn document_versions(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<Vec<DocumentVersionDto>> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| {
        Ok(ws
            .document_versions(id)?
            .into_iter()
            .map(DocumentVersionDto::from)
            .collect())
    })
}

/// Bring an old version back as a new one. Nothing is destroyed.
#[tauri::command]
#[specta::specta]
pub async fn document_restore_version(
    state: tauri::State<'_, AppState>,
    document_id: String,
    number: f64,
) -> IpcResult<DocumentVersionDto> {
    let id = parse_document_id(&document_id)?;
    let version =
        state.with_workspace(|ws| ws.restore_document_version(id, number.round() as i64))?;
    state.notify_document_changed();
    Ok(version.into())
}

#[tauri::command]
#[specta::specta]
pub async fn document_preview_bytes(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<DocumentPreviewBytesDto> {
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine;
    let id = parse_document_id(&document_id)?;
    let (mime, bytes) = state.with_workspace(|ws| ws.preview_bytes(id))?;
    Ok(DocumentPreviewBytesDto {
        mime,
        data: B64.encode(bytes),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn document_preview_html(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<String> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|ws| ws.preview_html(id))
}

#[tauri::command]
#[specta::specta]
pub async fn document_preview_table(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<TablePreviewDto> {
    let id = parse_document_id(&document_id)?;
    let preview = state.with_workspace(|ws| ws.preview_table(id))?;
    Ok(preview.into())
}

/// Decrypt the current version into a private temporary folder and open it in
/// the system's default application. Opening the same document again shows the
/// session already running rather than making a second copy.
#[tauri::command]
#[specta::specta]
pub async fn document_open_external(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<SessionDto> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|_| Ok(()))?;
    // The in-Horus editor holds the document as its own session; two editors
    // on one file would version each other's half-finished text.
    if state.horus_editor_sessions().contains(&id) {
        return Err(IpcError::new(
            ErrorCode::Busy,
            "this document is open in Horus's editor; save and close it there first",
        ));
    }
    let root = open_root(state.data_dir());
    let opened = state.with_workspace(|ws| {
        let mut sessions = state.documents_sessions();
        let (session, created) = sessions.open(ws, id, &root)?;
        let view = session.view();
        let path = session.file_path.clone();
        Ok((view, created, path))
    })?;
    let (view, created, path) = opened;
    if created {
        // Open the editor before anything watches: if no application can open
        // the file, the temporary copy is removed and the owner is told.
        let opened =
            tauri::async_runtime::spawn_blocking(move || open_with_system(path.as_os_str()))
                .await
                .map_err(|_| IpcError::internal())?;
        if let Err(error) = opened {
            state.with_workspace(|ws| {
                let mut sessions = state.documents_sessions();
                let _ = sessions.sync(ws, id);
                sessions.finish(id);
                Ok(())
            })?;
            return Err(error);
        }
        start_watch(app.clone(), id);
    }
    Ok(SessionDto {
        document_id: view.document_id.to_string(),
        file_name: view.file_name,
        started_at: view.started_at as f64,
        last_synced_at: view.last_synced_at as f64,
        reused: !created,
    })
}

/// "Done editing": one last sync, then the temporary copy is deleted.
#[tauri::command]
#[specta::specta]
pub async fn document_done_editing(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&document_id)?;
    let synced = state.with_workspace(|ws| {
        let mut sessions = state.documents_sessions();
        let outcome = sessions.sync(ws, id)?;
        sessions.finish(id);
        Ok(outcome)
    })?;
    if matches!(synced, Some(SessionSync::NewVersion(_))) {
        state.notify_document_changed();
    }
    Ok(())
}

/// What the in-Horus editor loads: the Markdown (for the version model), the
/// same content as Yjs state (for the editor), and the version it came from.
#[derive(Debug, Serialize, Type)]
pub struct DocumentEditDto {
    pub document_id: String,
    pub markdown: String,
    /// The document as Yjs state, base64, from `markdown_to_page`.
    pub state: String,
    pub version: f64,
}

/// Open the document in Horus's own Markdown editor. Refused while an
/// external editing session holds the file: two editors would version each
/// other's half-finished text.
#[tauri::command]
#[specta::specta]
pub async fn document_edit_load(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<DocumentEditDto> {
    let id = parse_document_id(&document_id)?;
    state.with_workspace(|_| Ok(()))?;
    if state.documents_sessions().is_active(id) {
        return Err(IpcError::new(
            ErrorCode::Busy,
            "this document is open in your editor; finish there first",
        ));
    }
    let loaded = state.with_workspace(|ws| {
        let markdown = ws.document_markdown(id)?;
        let yjs_state = ws.document_markdown_state(id)?;
        let (_, version, _) = ws.current_version(id)?;
        Ok((markdown, yjs_state, version))
    })?;
    let (markdown, yjs_state, version) = loaded;
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine;
    state.horus_editor_sessions().insert(id);
    Ok(DocumentEditDto {
        document_id: id.to_string(),
        markdown,
        state: B64.encode(yjs_state),
        version: version as f64,
    })
}

/// Save the editor's Markdown as a new version. An identical save writes
/// nothing, so Save twice makes one version, not two.
#[tauri::command]
#[specta::specta]
pub async fn document_edit_save(
    state: tauri::State<'_, AppState>,
    document_id: String,
    markdown: String,
) -> IpcResult<bool> {
    let id = parse_document_id(&document_id)?;
    if !state.horus_editor_sessions().contains(&id) {
        return Err(IpcError::new(
            ErrorCode::InvalidInput,
            "this document is not open in the editor",
        ));
    }
    let saved =
        state.with_workspace(|ws| Ok(ws.save_document_markdown(id, &markdown)?.is_some()))?;
    if saved {
        state.notify_document_changed();
    }
    Ok(saved)
}

/// Close the in-Horus editor session, freeing the document for the external
/// editor again. Unsaved edits stay in the webview and are the owner's.
#[tauri::command]
#[specta::specta]
pub async fn document_edit_close(
    state: tauri::State<'_, AppState>,
    document_id: String,
) -> IpcResult<()> {
    let id = parse_document_id(&document_id)?;
    state.horus_editor_sessions().remove(&id);
    Ok(())
}

/// The editing sessions in progress, for the "Editing in your app" state.
#[tauri::command]
#[specta::specta]
pub async fn document_sessions(state: tauri::State<'_, AppState>) -> IpcResult<Vec<SessionDto>> {
    Ok(state
        .documents_sessions()
        .views()
        .into_iter()
        .map(|view| SessionDto {
            document_id: view.document_id.to_string(),
            file_name: view.file_name,
            started_at: view.started_at as f64,
            last_synced_at: view.last_synced_at as f64,
            reused: false,
        })
        .collect())
}

/// Called by the Documents screen while it is on top, so a file dropped on the
/// window imports into Documents. Sends a boolean, never a path.
#[tauri::command]
#[specta::specta]
pub async fn document_set_drop_target(
    state: tauri::State<'_, AppState>,
    active: bool,
) -> IpcResult<()> {
    state.set_documents_drop_target(active);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn document_search(
    state: tauri::State<'_, AppState>,
    query: String,
) -> IpcResult<Vec<DocumentHitDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .search_documents(&query)?
            .into_iter()
            .map(|hit: DocumentHit| DocumentHitDto {
                document: hit.document.into(),
                snippet: hit.snippet,
            })
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn document_semantic_search(
    state: tauri::State<'_, AppState>,
    query: String,
) -> IpcResult<Vec<DocumentSemanticHitDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .semantic_search_documents(&query, 10)?
            .into_iter()
            .map(|hit: DocumentSemanticHit| DocumentSemanticHitDto {
                document: hit.document.into(),
                snippet: hit.snippet,
                score: hit.score as f64,
            })
            .collect())
    })
}

/// Embed the next batch of documents. The shell repeats this while it returns
/// a full batch, beside the page embedding batches.
#[tauri::command]
#[specta::specta]
pub async fn document_embed_batch(state: tauri::State<'_, AppState>) -> IpcResult<f64> {
    let count = state.with_workspace(|ws| ws.refresh_document_embeddings_batch())?;
    Ok(count as f64)
}

// --- The system dialogs -------------------------------------------------

async fn pick_file(app: tauri::AppHandle) -> IpcResult<Option<PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("HORUS_PICK_FILE") {
        return Ok(Some(PathBuf::from(path)));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Add a document")
            .blocking_pick_file()
    })
    .await
    .map_err(|_| IpcError::internal())?;
    match picked {
        None => Ok(None),
        Some(file) => file
            .into_path()
            .map(Some)
            .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a local file")),
    }
}

async fn pick_save_path(app: tauri::AppHandle, name: &str) -> IpcResult<Option<PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("HORUS_SAVE_DIR") {
        return Ok(Some(PathBuf::from(dir).join(export_name(name))));
    }
    let suggested = export_name(name);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Export the original file")
            .set_file_name(&suggested)
            .blocking_save_file()
    })
    .await
    .map_err(|_| IpcError::internal())?;
    match picked {
        None => Ok(None),
        Some(file) => file
            .into_path()
            .map(Some)
            .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a local folder")),
    }
}

/// A safe file name for an export: the last path component, no control
/// characters, bounded, never empty.
fn export_name(name: &str) -> String {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .trim_start_matches('.');
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "document".to_owned()
    } else {
        cleaned.chars().take(180).collect()
    }
}

// --- Watching an open session ------------------------------------------

/// Watch one editing session until it is closed, its lock has been gone for
/// ten seconds, or twelve hours pass. Every real change becomes a version.
fn start_watch(app: tauri::AppHandle, document_id: Uuid) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let Some(folder) = state
            .documents_sessions()
            .get(document_id)
            .map(|session| session.folder.clone())
        else {
            return;
        };
        // `notify` is the fast path; a failed watcher falls back to the poll.
        let (sender, receiver) = mpsc::channel::<()>();
        let watcher = notify::recommended_watcher(move |event: Result<notify::Event, _>| {
            if event.is_ok() {
                let _ = sender.send(());
            }
        })
        .ok()
        .and_then(|mut watcher| {
            use notify::Watcher;
            watcher
                .watch(&folder, notify::RecursiveMode::NonRecursive)
                .ok()
                .map(|()| watcher)
        });
        let mut lock_watch = LockWatch::default();
        let mut lock_seen = false;
        let mut reported_gone = false;
        loop {
            // Wait for a change event, but never longer than one second: the
            // poll is the fallback and also the moment the lock is checked.
            if watcher.is_some() {
                match receiver.recv_timeout(POLL_INTERVAL) {
                    Ok(()) => {
                        std::thread::sleep(DEBOUNCE);
                        while receiver.try_recv().is_ok() {}
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    // The watcher went away; the poll below is the fallback.
                    Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(POLL_INTERVAL),
                }
            } else {
                std::thread::sleep(POLL_INTERVAL);
            }

            let outcome = state.with_workspace(|ws| {
                let mut sessions = state.documents_sessions();
                sessions.sync(ws, document_id)
            });
            match outcome {
                Ok(Some(SessionSync::NewVersion(_))) => {
                    reported_gone = false;
                    state.notify_document_changed();
                }
                Ok(Some(SessionSync::FileGone)) => {
                    if !reported_gone {
                        reported_gone = true;
                        use tauri::Emitter;
                        let _ = app.emit("horus-document-file-gone", document_id.to_string());
                    }
                }
                Ok(Some(SessionSync::Unchanged)) => reported_gone = false,
                Ok(Some(SessionSync::DocumentGone)) | Ok(None) | Err(_) => {
                    let mut sessions = state.documents_sessions();
                    sessions.finish(document_id);
                    state.notify_document_changed();
                    return;
                }
            }

            let (expired, locks) = {
                let sessions = state.documents_sessions();
                match sessions.get(document_id) {
                    None => return,
                    Some(session) => {
                        let locks = std::fs::read_dir(&session.folder)
                            .map(|entries| {
                                entries.flatten().any(|entry| {
                                    horus_core::domain::is_lock_file(
                                        &entry.file_name().to_string_lossy(),
                                    )
                                })
                            })
                            .unwrap_or(false);
                        (session.expired(), locks)
                    }
                }
            };
            if locks {
                lock_seen = true;
            }
            let lock_closed = lock_seen && lock_watch.observe(locks);
            if expired || lock_closed {
                // One last look, then the copy goes.
                let _ = state.with_workspace(|ws| {
                    let mut sessions = state.documents_sessions();
                    let outcome = sessions.sync(ws, document_id)?;
                    sessions.finish(document_id);
                    Ok(outcome)
                });
                state.notify_document_changed();
                return;
            }
        }
    });
}

/// Final sync of every open session, then delete every temporary copy. Called
/// at vault lock and at app exit: no decrypted copy outlives either.
pub(crate) fn sync_and_stop_sessions(state: &AppState) {
    let ids: Vec<Uuid> = state
        .documents_sessions()
        .views()
        .into_iter()
        .map(|view| view.document_id)
        .collect();
    let mut changed = false;
    for id in ids {
        let outcome = state.with_workspace(|ws| {
            let mut sessions = state.documents_sessions();
            let outcome = sessions.sync(ws, id)?;
            sessions.finish(id);
            Ok(outcome)
        });
        if matches!(outcome, Ok(Some(SessionSync::NewVersion(_)))) {
            changed = true;
        }
    }
    // Anything left (a session whose document disappeared) is cleaned too.
    state.documents_sessions().stop_all();
    // The in-Horus editor holds no decrypted copy, but its open state must not
    // survive a lock either: the owner re-opens the editor fresh.
    state.horus_editor_sessions().clear();
    if changed {
        state.notify_document_changed();
    }
}

/// Extract the text of every document that needs it, one at a time. The
/// decrypted bytes are read under the vault lock; parsing runs after it is
/// released, so a save is never stuck behind a PDF.
pub(crate) fn start_text_catch_up(app: &tauri::AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        loop {
            let stale = match state.with_workspace(|ws| ws.next_stale_document_text()) {
                Ok(Some(stale)) => stale,
                Ok(None) => break,
                Err(_) => break,
            };
            let extracted = extract_document_text(&stale.kind, &stale.bytes);
            let stored = state.with_workspace(|ws| {
                ws.store_document_text(stale.id, stale.version_number, &extracted)
            });
            if stored.is_err() {
                break;
            }
        }
        state.notify_document_changed();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use horus_core::domain::{EditingSession, Workspace};

    #[test]
    fn export_names_never_carry_a_path_or_a_leading_dot() {
        assert_eq!(export_name("Essay.pdf"), "Essay.pdf");
        assert_eq!(export_name("/tmp/../Essay.pdf"), "Essay.pdf");
        assert_eq!(export_name("../../.hidden"), "hidden");
        assert_eq!(export_name("   "), "document");
        assert!(!export_name("a\nb.pdf").contains('\n'));
    }

    #[test]
    fn locking_ends_with_the_same_lock_rule_the_core_tests() {
        // The desktop uses the core's watch; a missing lock must not close a
        // session before one was ever seen.
        assert_eq!(horus_core::domain::LOCK_GONE_MS, 10_000);
        let mut watch = LockWatch::default();
        assert!(!watch.observe(false));
    }

    #[test]
    fn a_session_begins_at_the_current_version() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create_with_params(
            dir.path(),
            &secrecy::SecretString::from("correct horse battery".to_owned()),
            horus_core::vault::KdfParams::OWASP_MIN,
        )
        .unwrap();
        let document = ws
            .import_document(&mut std::io::Cursor::new(b"first".to_vec()), "a.txt", None)
            .unwrap();
        let session = EditingSession::open(&ws, document.id, runtime.path()).unwrap();
        assert_eq!(session.started_from, 1);
        session.cleanup();
    }

    #[test]
    fn a_markdown_document_loads_and_saves_through_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create_with_params(
            dir.path(),
            &secrecy::SecretString::from("correct horse battery".to_owned()),
            horus_core::vault::KdfParams::OWASP_MIN,
        )
        .unwrap();
        let document = ws
            .import_document(
                &mut std::io::Cursor::new("# Notes\n\nHello **world**.".as_bytes().to_vec()),
                "notes.md",
                None,
            )
            .unwrap();
        // The load round-trips the file's own bytes.
        assert_eq!(
            ws.document_markdown(document.id).unwrap(),
            "# Notes\n\nHello **world**."
        );
        // The Yjs state is a valid update that opens the same content.
        let state = ws.document_markdown_state(document.id).unwrap();
        let markdown_from_state =
            horus_core::domain::page_markdown("Notes", &state, &Default::default()).unwrap();
        assert!(markdown_from_state.contains("Hello **world**."));
        // A changed save writes a new version; an identical save writes none.
        assert!(ws
            .save_document_markdown(document.id, "# Notes\n\nGoodbye.")
            .unwrap()
            .is_some());
        assert!(ws
            .save_document_markdown(document.id, "# Notes\n\nGoodbye.")
            .unwrap()
            .is_none());
        assert_eq!(
            ws.document_markdown(document.id).unwrap(),
            "# Notes\n\nGoodbye."
        );
    }

    #[test]
    fn a_non_markdown_document_refuses_the_editor_seam() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create_with_params(
            dir.path(),
            &secrecy::SecretString::from("correct horse battery".to_owned()),
            horus_core::vault::KdfParams::OWASP_MIN,
        )
        .unwrap();
        let document = ws
            .import_document(
                &mut std::io::Cursor::new(b"not text".to_vec()),
                "a.bin",
                None,
            )
            .unwrap();
        assert!(ws.document_markdown(document.id).is_err());
        assert!(ws.document_markdown_state(document.id).is_err());
        assert!(ws.save_document_markdown(document.id, "x").is_err());
    }
}
