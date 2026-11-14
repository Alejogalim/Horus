//! Keys commands: the vault's passwords, API keys and secure notes.
//!
//! Kept apart from `commands.rs` so parallel feature work merges cleanly.
//! Secrets cross this boundary in exactly two directions: `key_reveal`
//! returns one to the view that asked, and `key_create`/`key_update` take one
//! in. Nothing here logs, formats or serialises a secret.

use std::time::Duration;

use horus_core::domain::{
    check_secret, generate_passphrase, generate_password, Clipboard, ClipboardError, KeyInput,
    KeyKind, KeySummary, KeyUpdate, PassphraseOptions, PasswordOptions, Secret, UreqBreachClient,
    CLIPBOARD_CLEAR_MS,
};
use horus_core::door::now_ms;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use uuid::Uuid;

use crate::commands::AppState;
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

/// A key without its secret. This is the only shape the list, the detail view
/// and search ever return.
#[derive(Debug, Serialize, Type)]
pub struct KeyDto {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub username: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    /// The future "used by <source>" marker.
    pub used_by: Option<String>,
    /// Unix milliseconds.
    pub created_at: f64,
    /// Unix milliseconds.
    pub updated_at: f64,
    /// Set while the key is in the trash.
    pub deleted_at: Option<f64>,
    /// The last breach answer, if the owner ever asked for one.
    pub breach_count: Option<f64>,
    pub breach_checked_at: Option<f64>,
}

impl From<KeySummary> for KeyDto {
    fn from(key: KeySummary) -> Self {
        Self {
            id: key.id.to_string(),
            name: key.name,
            kind: key.kind,
            username: key.username,
            url: key.url,
            notes: key.notes,
            used_by: key.used_by,
            created_at: key.created_at as f64,
            updated_at: key.updated_at as f64,
            deleted_at: key.deleted_at.map(|ms| ms as f64),
            breach_count: key.breach_count.map(|count| count as f64),
            breach_checked_at: key.breach_checked_at.map(|ms| ms as f64),
        }
    }
}

/// The editable fields of a key, in the shape the form sends them. `secret`
/// is required when creating and optional when editing.
#[derive(Debug, Deserialize, Type)]
pub struct KeyDraftDto {
    pub name: String,
    pub kind: String,
    pub username: Option<String>,
    pub url: Option<String>,
    pub secret: Option<String>,
    pub notes: Option<String>,
    pub used_by: Option<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct BreachResultDto {
    pub count: f64,
    pub checked_at: f64,
}

fn parse_key_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid key id"))
}

fn parse_kind(kind: &str) -> IpcResult<KeyKind> {
    KeyKind::parse(kind).map_err(IpcError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn key_list(state: State<'_, AppState>) -> IpcResult<Vec<KeyDto>> {
    state.with_workspace(|ws| Ok(ws.list_keys()?.into_iter().map(KeyDto::from).collect()))
}

/// Keys in the trash, most recently deleted first.
#[tauri::command]
#[specta::specta]
pub async fn key_trash_list(state: State<'_, AppState>) -> IpcResult<Vec<KeyDto>> {
    state.with_workspace(|ws| Ok(ws.list_key_trash()?.into_iter().map(KeyDto::from).collect()))
}

#[tauri::command]
#[specta::specta]
pub async fn key_get(state: State<'_, AppState>, key_id: String) -> IpcResult<KeyDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    state.with_workspace(|ws| Ok(ws.get_key(id)?.into()))
}

#[tauri::command]
#[specta::specta]
pub async fn key_create(state: State<'_, AppState>, input: KeyDraftDto) -> IpcResult<KeyDto> {
    let kind = parse_kind(&input.kind)?;
    let secret = input
        .secret
        .ok_or_else(|| IpcError::new(ErrorCode::InvalidInput, "the secret is empty"))?;
    let key = KeyInput {
        name: input.name,
        kind,
        username: input.username,
        url: input.url,
        secret: Secret::new(secret),
        notes: input.notes,
        used_by: input.used_by,
    };
    state.with_workspace(|ws| Ok(ws.create_key(key)?.into()))
}

/// Save an edit. `secret: None` keeps the stored secret, because the form
/// never receives it.
#[tauri::command]
#[specta::specta]
pub async fn key_update(
    state: State<'_, AppState>,
    key_id: String,
    input: KeyDraftDto,
) -> IpcResult<KeyDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    let kind = parse_kind(&input.kind)?;
    let update = KeyUpdate {
        name: input.name,
        kind,
        username: input.username,
        url: input.url,
        secret: input.secret.map(Secret::new),
        notes: input.notes,
        used_by: input.used_by,
    };
    state.with_workspace(|ws| Ok(ws.update_key(id, update)?.into()))
}

/// The one command that returns a secret. The UI shows it for 30 seconds at
/// most, hides it when the item is left, and never stores it.
#[tauri::command]
#[specta::specta]
pub async fn key_reveal(state: State<'_, AppState>, key_id: String) -> IpcResult<String> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    state.with_workspace(|ws| Ok(ws.key_secret(id)?.expose().to_owned()))
}

/// Put a secret on the system clipboard from Rust, then clear it after 30
/// seconds (or at lock) if the clipboard still holds it.
#[tauri::command]
#[specta::specta]
pub async fn key_copy_secret(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    key_id: String,
) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    let secret = state.with_workspace(|ws| ws.key_secret(id))?;
    let clipboard = SystemClipboard::new(app.clone());
    state
        .clipboard_guard()
        .copy(&clipboard, secret, now_ms())
        .map_err(IpcError::from)?;

    // The webview never sees the secret, so the timer lives here.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(CLIPBOARD_CLEAR_MS as u64));
        let state = app.state::<AppState>();
        let clipboard = SystemClipboard::new(app.clone());
        state.clipboard_guard().clear_if_due(&clipboard, now_ms());
    });
    Ok(())
}

/// Bring a key back from the Keys trash.
#[tauri::command]
#[specta::specta]
pub async fn key_restore(state: State<'_, AppState>, key_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    state.with_workspace(|ws| ws.restore_key(id))
}

/// Move a key to the Keys trash; it can be restored for 30 days.
#[tauri::command]
#[specta::specta]
pub async fn key_delete(state: State<'_, AppState>, key_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    state.with_workspace(|ws| ws.trash_key(id))
}

/// Remove a trashed key for good.
#[tauri::command]
#[specta::specta]
pub async fn key_purge(state: State<'_, AppState>, key_id: String) -> IpcResult<()> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    state.with_workspace(|ws| ws.purge_key(id))
}

/// Keys matching name, username, url, kind or `used_by`. Never the secret.
#[tauri::command]
#[specta::specta]
pub async fn key_search(state: State<'_, AppState>, query: String) -> IpcResult<Vec<KeyDto>> {
    state.with_workspace(|ws| {
        Ok(ws
            .search_keys(&query)?
            .into_iter()
            .map(KeyDto::from)
            .collect())
    })
}

#[tauri::command]
#[specta::specta]
pub async fn key_generate(
    mode: String,
    length: f64,
    symbols: bool,
    digits: bool,
    exclude_ambiguous: bool,
    words: f64,
    separator: String,
) -> IpcResult<String> {
    let generated = if mode == "passphrase" {
        generate_passphrase(&PassphraseOptions {
            words: words.round().max(0.0) as usize,
            separator,
        })
    } else {
        generate_password(&PasswordOptions {
            length: length.round().max(0.0) as usize,
            symbols,
            digits,
            exclude_ambiguous,
        })
    };
    generated.map_err(IpcError::from)
}

/// Ask Have I Been Pwned, sending only the first five characters of the
/// secret's SHA-1. The network call runs off the vault lock; the answer is a
/// count and a time.
#[tauri::command]
#[specta::specta]
pub async fn key_check_breach(
    state: State<'_, AppState>,
    key_id: String,
) -> IpcResult<BreachResultDto> {
    state.with_workspace(|_| Ok(()))?;
    let id = parse_key_id(&key_id)?;
    // Hold the secret only for the request; the closure drops and zeroes it.
    let secret = state.with_workspace(|ws| ws.key_secret(id))?;
    let now = now_ms();
    let checked = tauri::async_runtime::spawn_blocking(move || {
        let client = UreqBreachClient::new();
        check_secret(&client, &secret, now)
    })
    .await
    .map_err(|_| IpcError::internal())?;
    let result = checked.map_err(|_| {
        IpcError::new(
            ErrorCode::Unavailable,
            "the leak check service could not be reached",
        )
    })?;
    let updated = state.with_workspace(|ws| ws.record_breach(id, result))?;
    Ok(BreachResultDto {
        count: updated.breach_count.unwrap_or(0) as f64,
        checked_at: updated.breach_checked_at.unwrap_or(0) as f64,
    })
}

/// The clipboard plugin, seen through the small trait `horus-core` tests with
/// a fake. The plugin keeps one `arboard` clipboard for the app, so a copy
/// stays alive while Horus runs.
pub(crate) struct SystemClipboard {
    app: tauri::AppHandle,
}

impl SystemClipboard {
    pub(crate) fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

impl Clipboard for SystemClipboard {
    fn read_text(&self) -> std::result::Result<Option<String>, ClipboardError> {
        // An empty clipboard is an error to the plugin, not to us.
        Ok(self.app.clipboard().read_text().ok())
    }

    fn write_text(&self, text: &str) -> std::result::Result<(), ClipboardError> {
        // `write_secret` asks clipboard managers to keep it out of history.
        self.app
            .clipboard()
            .write_secret(text)
            .map_err(|_| ClipboardError)
    }

    fn clear(&self) -> std::result::Result<(), ClipboardError> {
        self.app.clipboard().clear().map_err(|_| ClipboardError)
    }
}
