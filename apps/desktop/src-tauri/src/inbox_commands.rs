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

#[derive(Debug, Serialize, Type)]
pub struct InboxSuggestionDto {
    pub id: String,
    pub target_page_id: String,
    pub target_title: String,
    pub origin_app: String,
    /// The Markdown the page would become.
    pub proposal: String,
    /// The page's Markdown right now, to build the difference.
    pub base: String,
    /// Unix milliseconds.
    pub created_at: f64,
    /// True when the target changed since the suggestion was made.
    pub page_changed: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct SuggestionAcceptDto {
    pub applied: bool,
    pub page_changed: bool,
}

fn parse_page_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid page id"))
}

fn parse_suggestion_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid suggestion id"))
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

/// Suggested edits waiting for review, with their page's current Markdown.
#[tauri::command]
#[specta::specta]
pub async fn inbox_suggestions(state: State<'_, AppState>) -> IpcResult<Vec<InboxSuggestionDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .list_suggestions()?
            .into_iter()
            .map(|suggestion| InboxSuggestionDto {
                id: suggestion.id.to_string(),
                target_page_id: suggestion.target_page_id.to_string(),
                target_title: suggestion.target_title,
                origin_app: suggestion.origin_app,
                proposal: suggestion.proposal,
                base: suggestion.base,
                created_at: suggestion.created_at as f64,
                page_changed: suggestion.page_changed,
            })
            .collect())
    })
}

/// Apply a suggestion to its page. `force` accepts a page that changed since
/// the suggestion was made.
#[tauri::command]
#[specta::specta]
pub async fn inbox_accept_suggestion(
    state: State<'_, AppState>,
    suggestion_id: String,
    force: bool,
) -> IpcResult<SuggestionAcceptDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_suggestion_id(&suggestion_id)?;
    let outcome = state.with_workspace(|ws: &mut Workspace| ws.accept_suggestion(id, force))?;
    Ok(SuggestionAcceptDto {
        applied: outcome.applied,
        page_changed: outcome.page_changed,
    })
}

/// Drop a suggested edit without touching the page.
#[tauri::command]
#[specta::specta]
pub async fn inbox_reject_suggestion(
    state: State<'_, AppState>,
    suggestion_id: String,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_suggestion_id(&suggestion_id)?;
    state.with_workspace(|ws: &mut Workspace| ws.reject_suggestion(id))
}
