//! Exporting the vault as Markdown and importing a folder of it.
//!
//! The folder is chosen by a dialog in Rust, so the webview never sends a
//! path. Export writes plain, unencrypted Markdown: the same warning the
//! single-page export gives applies, and the UI says so.

use serde::Serialize;
use specta::Type;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use horus_core::domain::{ExportSummary, ImportSummary};

use crate::commands::AppState;
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

/// What an export wrote, for the confirmation.
#[derive(Debug, Serialize, Type)]
pub struct ExportSummaryDto {
    pub pages: u32,
    pub pictures: u32,
    pub collections: u32,
    pub skipped: u32,
}

/// What an import created, for the summary the person is shown.
#[derive(Debug, Serialize, Type)]
pub struct ImportSummaryDto {
    pub root_page_id: String,
    pub pages: u32,
    pub links_resolved: u32,
    pub links_unresolved: u32,
    pub pictures: u32,
    pub skipped: u32,
}

impl From<ExportSummary> for ExportSummaryDto {
    fn from(summary: ExportSummary) -> Self {
        Self {
            pages: summary.pages as u32,
            pictures: summary.pictures as u32,
            collections: summary.collections as u32,
            skipped: summary.skipped as u32,
        }
    }
}

impl From<ImportSummary> for ImportSummaryDto {
    fn from(summary: ImportSummary) -> Self {
        Self {
            root_page_id: summary.root_page_id.to_string(),
            pages: summary.pages as u32,
            links_resolved: summary.links_resolved as u32,
            links_unresolved: summary.links_unresolved as u32,
            pictures: summary.pictures as u32,
            skipped: summary.skipped as u32,
        }
    }
}

/// Export a page and its subpages (`pageId`) or every page (`null`) as a
/// folder of Markdown files. Resolves to `null` when the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn export_pages_markdown(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    page_id: Option<String>,
    folder_name: String,
) -> IpcResult<Option<ExportSummaryDto>> {
    // A locked vault answers before anything else, and never opens a dialog.
    state.with_workspace(|_| Ok(()))?;
    let only = match page_id {
        Some(id) => Some(
            Uuid::parse_str(&id)
                .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid page id"))?,
        ),
        None => None,
    };
    let Some(root) = pick_folder(
        app.clone(),
        "Choose where to export",
        &folder_name,
        "HORUS_SAVE_DIR",
    )
    .await?
    else {
        return Ok(None);
    };
    let summary = blocking(move || {
        let root = horus_core::domain::checked_root(&root).map_err(IpcError::from)?;
        app.state::<AppState>()
            .with_workspace(|ws| ws.export_markdown(&root, only))
    })
    .await?;
    Ok(Some(summary.into()))
}

/// Import a folder of Markdown as pages under one new "Imported" page.
/// Resolves to `null` when the dialog was cancelled.
#[tauri::command]
#[specta::specta]
pub async fn import_markdown_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> IpcResult<Option<ImportSummaryDto>> {
    state.with_workspace(|_| Ok(()))?;
    let Some(folder) = pick_folder(
        app.clone(),
        "Choose a folder of Markdown",
        "Vault",
        "HORUS_PICK_FOLDER",
    )
    .await?
    else {
        return Ok(None);
    };
    // A large folder must not hold the UI: reading and writing it happens on a
    // worker thread, which yields to the window the whole time.
    let summary = blocking(move || {
        app.state::<AppState>()
            .with_workspace(|ws| ws.import_markdown(&folder))
    })
    .await?;
    Ok(Some(summary.into()))
}

/// Run blocking work off the async runtime, so the window stays responsive.
async fn blocking<T, F>(work: F) -> IpcResult<T>
where
    F: FnOnce() -> IpcResult<T> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| IpcError::internal())?
}

/// The system folder dialog, skipped in debug builds when `debug_var` names a
/// folder, so the flow can be tested unattended. The export uses the same
/// `HORUS_SAVE_DIR` as the single-page export; the import uses
/// `HORUS_PICK_FOLDER`.
async fn pick_folder(
    app: tauri::AppHandle,
    title: &'static str,
    folder_name: &str,
    debug_var: &'static str,
) -> IpcResult<Option<std::path::PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os(debug_var) {
        return Ok(Some(std::path::PathBuf::from(dir)));
    }
    #[cfg(not(debug_assertions))]
    let _ = debug_var;
    let name = folder_name.to_owned();
    let picked = blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_title(title)
            .set_file_name(&name)
            .blocking_pick_folder();
        Ok(picked)
    })
    .await?;
    match picked {
        None => Ok(None),
        Some(folder) => folder
            .into_path()
            .map(Some)
            .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a local folder")),
    }
}
