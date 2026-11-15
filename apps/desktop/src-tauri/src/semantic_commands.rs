//! Search by meaning: the owner's side of the local embedding index.
//!
//! The model lives beside the vault, is loaded only after an explicit
//! download, and indexing runs one batch per call so the vault lock is held
//! for seconds at most. The webview drives the batches in the background while
//! the vault settings show progress.

use std::sync::Arc;

use horus_core::domain::semantic::{
    model_dir, model_folder_bytes, Embedder, FastEmbedder, SemanticHit, SemanticStatus,
    DEFAULT_SEMANTIC_RESULTS, MODEL_READY_BYTES,
};
use horus_core::domain::Workspace;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::commands::{AppState, PageDto};
use crate::error::IpcError;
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
    /// Bytes the model has on disk right now. Rises while it downloads.
    pub disk_bytes: f64,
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
            disk_bytes: status.disk_bytes as f64,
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

/// Do the slow work (a model download or load) with **no vault lock held**,
/// then adopt the result under a brief lock. A 127 MB fetch must never stall a
/// save, a door request or `vault_lock`.
async fn load_off_lock<T, F>(state: &AppState, work: F) -> IpcResult<()>
where
    T: Embedder + 'static,
    F: FnOnce(std::path::PathBuf) -> horus_core::Result<T> + Send + 'static,
{
    let dir = model_dir(state.data_dir());
    let embedder = tauri::async_runtime::spawn_blocking(move || work(dir))
        .await
        .map_err(|_| IpcError::internal())??;
    state.with_workspace(|ws| {
        ws.set_embedder(Box::new(embedder));
        Ok(())
    })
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
    if !state.is_unlocked() {
        return Err(IpcError::locked());
    }
    // Both the check and the load only need the folder, so neither touches the
    // vault lock.
    let dir = model_dir(state.data_dir());
    if model_folder_bytes(&dir) >= MODEL_READY_BYTES {
        load_off_lock(state.inner(), |dir| FastEmbedder::load(&dir)).await?;
    }
    state.with_workspace(|ws| Ok(ws.semantic_status()?.into()))
}

/// Fetch the model (a few hundred megabytes) and load it. Only the owner's
/// explicit click may run this; the size is shown first. The network work runs
/// outside the vault lock, so the rest of Horus stays usable while it runs.
#[tauri::command]
#[specta::specta]
pub async fn semantic_download_model(state: State<'_, AppState>) -> IpcResult<SemanticStatusDto> {
    if !state.is_unlocked() {
        return Err(IpcError::locked());
    }
    load_off_lock(state.inner(), |dir| FastEmbedder::load(&dir)).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use horus_core::domain::semantic::FakeEmbedder;
    use horus_core::vault::KdfParams;
    use secrecy::SecretString;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    fn unlocked_state(dir: &Path) -> AppState {
        let state = AppState::new(
            dir.to_path_buf(),
            None,
            crate::connector_host::Connectors::unavailable(),
        )
        .unwrap();
        let workspace = Workspace::create_with_params(
            dir,
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        let (_, ticket) = state.session().begin().unwrap();
        assert!(state.session().finish(ticket.unwrap(), Some(workspace)));
        state
    }

    /// A model load or download runs on its own thread; the vault must stay
    /// usable while it does. The 250 ms fake stands in for the network.
    #[test]
    fn loading_the_model_does_not_hold_the_vault_lock() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(unlocked_state(dir.path()));
        let started = Arc::new(AtomicBool::new(false));
        let (finished, wait_for_finish) = mpsc::channel();
        let worker = {
            let state = state.clone();
            let started = started.clone();
            std::thread::spawn(move || {
                let result = tauri::async_runtime::block_on(load_off_lock(&state, move |_| {
                    started.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(250));
                    Ok(FakeEmbedder::new())
                }));
                finished.send(result.is_ok()).unwrap();
            })
        };

        let deadline = Instant::now() + Duration::from_secs(5);
        while !started.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            started.load(Ordering::SeqCst),
            "the fake load never started"
        );

        // The vault lock is free while the slow work runs.
        let began = Instant::now();
        state.with_workspace(|_| Ok(())).unwrap();
        let waited = began.elapsed();
        assert!(
            waited < Duration::from_millis(100),
            "the vault lock was held for {waited:?}"
        );

        assert!(wait_for_finish
            .recv_timeout(Duration::from_secs(5))
            .unwrap());
        worker.join().unwrap();
        assert!(state.with_workspace(|ws| Ok(ws.embedder_ready())).unwrap());
    }
}
