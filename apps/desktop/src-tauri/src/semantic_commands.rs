//! Search by meaning: the owner's side of the local embedding index.
//!
//! The model lives beside the vault, is loaded only after an explicit
//! download, and indexing runs one batch per call so the vault lock is held
//! for seconds at most. The webview drives the batches in the background while
//! the vault settings show progress.

use std::sync::Arc;

use horus_core::domain::semantic::{SemanticHit, SemanticStatus, DEFAULT_SEMANTIC_RESULTS};
use horus_core::domain::Workspace;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::commands::{AppState, PageDto};
use crate::error::{ErrorCode, IpcError};
use crate::session::Session;

type IpcResult<T> = Result<T, IpcError>;

#[derive(Debug, Serialize, Type)]
pub struct SemanticStatusDto {
    pub model: String,
    /// Size of the download, shown before it is fetched.
    pub model_bytes: f64,
    /// Whether the model is on disk.
    pub downloaded: bool,
    /// Whether it is loaded and semantic search can answer now.
    pub ready: bool,
    pub total_pages: f64,
    pub indexed_pages: f64,
    pub pending_pages: f64,
    pub chunks: f64,
    /// Bytes the vectors take inside the encrypted vault.
    pub vector_bytes: f64,
}

impl From<SemanticStatus> for SemanticStatusDto {
    fn from(status: SemanticStatus) -> Self {
        Self {
            model: status.model,
            model_bytes: status.model_bytes as f64,
            downloaded: status.downloaded,
            ready: status.ready,
            total_pages: status.total_pages as f64,
            indexed_pages: status.indexed_pages as f64,
            pending_pages: status.pending_pages as f64,
            chunks: status.chunks as f64,
            vector_bytes: status.vector_bytes as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct SemanticHitDto {
    pub page: PageDto,
    pub snippet: String,
    pub score: f64,
}

impl From<SemanticHit> for SemanticHitDto {
    fn from(hit: SemanticHit) -> Self {
        Self {
            page: hit.page.into(),
            snippet: hit.snippet,
            score: hit.score as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct SemanticBatchDto {
    /// Pages embedded by this call; zero means the index is up to date.
    pub indexed: f64,
    pub status: SemanticStatusDto,
}

/// Run one workspace operation off the async worker threads: loading the model
/// and embedding take seconds, and the vault guard must be released between
/// batches.
async fn blocking<T: Send + 'static>(
    session: Arc<Session<Workspace>>,
    work: impl FnOnce(&mut Workspace) -> horus_core::Result<T> + Send + 'static,
) -> IpcResult<T> {
    let joined = tauri::async_runtime::spawn_blocking(move || session.with(work))
        .await
        .map_err(|_| IpcError::internal())?;
    match joined {
        Some(result) => Ok(result?),
        None => Err(IpcError::locked()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn semantic_status(state: State<'_, AppState>) -> IpcResult<SemanticStatusDto> {
    state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))
}

/// Load the model if it is already on disk. This never fetches anything: the
/// app calls it after unlock so semantic search is ready without a surprise
/// download.
#[tauri::command]
#[specta::specta]
pub async fn semantic_prepare(state: State<'_, AppState>) -> IpcResult<SemanticStatusDto> {
    let session = state.session_arc();
    blocking(session, |ws| ws.prepare_embedder(false)).await?;
    state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))
}

/// Fetch the model (a few hundred megabytes) and load it. Only the owner's
/// explicit click may run this; the size is shown first.
#[tauri::command]
#[specta::specta]
pub async fn semantic_download_model(state: State<'_, AppState>) -> IpcResult<SemanticStatusDto> {
    let session = state.session_arc();
    let loaded = blocking(session, |ws| ws.prepare_embedder(true)).await?;
    if !loaded {
        return Err(IpcError::new(
            ErrorCode::Unavailable,
            "the model could not be loaded",
        ));
    }
    state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))
}

/// Embed the next batch of stale pages and report progress. The caller repeats
/// this while `pending_pages` is above zero, so each call releases the vault.
#[tauri::command]
#[specta::specta]
pub async fn semantic_refresh_batch(state: State<'_, AppState>) -> IpcResult<SemanticBatchDto> {
    let session = state.session_arc();
    let indexed = blocking(session, |ws| ws.refresh_embeddings_batch()).await?;
    let status = state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))?;
    Ok(SemanticBatchDto {
        indexed: indexed as f64,
        status,
    })
}

/// Find pages by meaning. The owner sees every page in their own vault, so the
/// local command does not filter; the door applies visibility for apps.
#[tauri::command]
#[specta::specta]
pub async fn semantic_search(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> IpcResult<Vec<SemanticHitDto>> {
    let session = state.session_arc();
    let limit = if limit == 0 {
        DEFAULT_SEMANTIC_RESULTS
    } else {
        limit as usize
    };
    let hits = blocking(session, move |ws| {
        ws.semantic_search(&query, limit, &|_| true)
    })
    .await?;
    Ok(hits.into_iter().map(SemanticHitDto::from).collect())
}

/// Forget every stored vector. The next refresh rebuilds them; useful after
/// changing the model or when the owner wants the space back.
#[tauri::command]
#[specta::specta]
pub async fn semantic_rebuild(state: State<'_, AppState>) -> IpcResult<SemanticStatusDto> {
    state.with_workspace(|ws| ws.clear_embeddings())?;
    state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))
}
