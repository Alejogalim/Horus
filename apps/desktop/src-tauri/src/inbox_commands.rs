//! Inbox commands: the pinned page, its waiting notes, and review actions.
//!
//! Kept apart from `commands.rs` so parallel feature work merges cleanly.

use horus_core::domain::Workspace;
use serde::Serialize;
use specta::Type;
use tauri::State;
use uuid::Uuid;

use crate::commands::{AppState, PageDto};
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

#[derive(Debug, Serialize, Type)]
pub struct InboxStatusDto {
    /// The pinned Inbox page, created on first use.
    pub page_id: String,
    /// How many things wait: notes plus suggested edits.
    pub count: f64,
}

#[derive(Debug, Serialize, Type)]
pub struct InboxNoteDto {
    pub page: PageDto,
    /// The app that wrote the note, e.g. "Claude Code".
    pub origin_app: String,
}

#[derive(Debug, Serialize, Type)]
pub struct PageOriginDto {
    pub page_id: String,
    pub app: String,
}

fn parse_page_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid page id"))
}

/// The Inbox page and how many items wait in it. Creates the page on first use.
#[tauri::command]
#[specta::specta]
pub async fn inbox_status(state: State<'_, AppState>) -> IpcResult<InboxStatusDto> {
    state.with_workspace(|ws| {
        let page_id = ws.ensure_inbox()?;
        Ok(InboxStatusDto {
            page_id: page_id.to_string(),
            count: ws.inbox_count()? as f64,
        })
    })
}

/// Notes waiting in the Inbox, oldest first.
#[tauri::command]
#[specta::specta]
pub async fn inbox_list(state: State<'_, AppState>) -> IpcResult<Vec<InboxNoteDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_inbox()?
            .into_iter()
            .map(|note| InboxNoteDto {
                page: note.page.into(),
                origin_app: note.origin_app,
            })
            .collect())
    })
}

/// File a waiting note under a page (or at the top level with null).
#[tauri::command]
#[specta::specta]
pub async fn inbox_keep(
    state: State<'_, AppState>,
    page_id: String,
    parent_id: Option<String>,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    let parent = parent_id.as_deref().map(parse_page_id).transpose()?;
    state.with_workspace(|ws: &mut Workspace| ws.keep_inbox_item(id, parent))
}

/// Send a waiting note to the trash.
#[tauri::command]
#[specta::specta]
pub async fn inbox_discard(state: State<'_, AppState>, page_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_page_id(&page_id)?;
    state.with_workspace(|ws: &mut Workspace| ws.discard_inbox_item(id))
}

/// Which app wrote each page, for the "from <app>" badge after it is kept.
#[tauri::command]
#[specta::specta]
pub async fn inbox_origins(state: State<'_, AppState>) -> IpcResult<Vec<PageOriginDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .page_origins()?
            .into_iter()
            .map(|origin| PageOriginDto {
                page_id: origin.page_id.to_string(),
                app: origin.app,
            })
            .collect())
    })
}
