//! The door's Tauri commands: pairing, scopes, revoke and the access log.
//!
//! Everything here is the owner's side of the door (the Connected apps screen).
//! Apps themselves never reach these commands: they come in through the socket
//! or HTTP, in `door_server`.

use horus_core::domain::Workspace;
use horus_core::door::{apps, log, scopes::AppScopes, App, LogEntry};
use serde::Serialize;
use specta::Type;
use tauri::State;
use uuid::Uuid;

use crate::commands::AppState;
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

#[derive(Debug, Serialize, Type)]
pub struct AppDto {
    pub id: String,
    pub name: String,
    /// The first characters of the token, so two apps can be told apart.
    pub token_hint: String,
    pub scopes: ScopeDto,
    pub cloud_allowed: bool,
    /// Unix milliseconds.
    pub created_at: f64,
    /// Unix milliseconds.
    pub last_used_at: Option<f64>,
    pub revoked: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct ScopeDto {
    pub sections: Vec<String>,
    pub tags: Vec<String>,
    pub subtrees: Vec<String>,
    pub collections: Vec<String>,
}

#[derive(Debug, Serialize, Type)]
pub struct PairedAppDto {
    pub app: AppDto,
    /// The token, shown once. Horus keeps only its hash, so it cannot be
    /// recovered later: pair the app again if it is lost.
    pub token: String,
    /// The exact command that pairs a Claude Code session with this app.
    pub mcp_command: String,
}

#[derive(Debug, Serialize, Type)]
pub struct LogEntryDto {
    pub id: String,
    pub app_name: String,
    /// Unix milliseconds.
    pub at: f64,
    pub kind: String,
    pub name: String,
    pub item_count: f64,
    pub result_code: String,
}

#[derive(Debug, serde::Deserialize, Type)]
pub struct ScopeInput {
    pub sections: Vec<String>,
    pub tags: Vec<String>,
    pub subtrees: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub document_folders: Vec<String>,
}

impl From<&App> for AppDto {
    fn from(app: &App) -> Self {
        Self {
            id: app.id.to_string(),
            name: app.name.clone(),
            token_hint: app.token_hint.clone(),
            scopes: ScopeDto {
                sections: app.scopes.sections.iter().cloned().collect(),
                tags: app.scopes.tags.iter().cloned().collect(),
                subtrees: app
                    .scopes
                    .subtrees
                    .iter()
                    .map(|id| id.to_string())
                    .collect(),
                collections: app.scopes.collections.iter().cloned().collect(),
            },
            cloud_allowed: app.cloud_allowed,
            created_at: app.created_at as f64,
            last_used_at: app.last_used_at.map(|ms| ms as f64),
            revoked: app.is_revoked(),
        }
    }
}

impl From<horus_core::door::projects::ProjectsLogEntry> for LogEntryDto {
    fn from(entry: horus_core::door::projects::ProjectsLogEntry) -> Self {
        Self {
            id: entry.id.to_string(),
            app_name: entry.app_name,
            at: entry.at as f64,
            kind: entry.kind,
            name: entry.name,
            item_count: entry.item_count as f64,
            result_code: entry.result_code,
        }
    }
}

impl From<LogEntry> for LogEntryDto {
    fn from(entry: LogEntry) -> Self {
        Self {
            id: entry.id.to_string(),
            app_name: entry.app_name,
            at: entry.at as f64,
            kind: entry.kind,
            name: entry.name,
            item_count: entry.item_count as f64,
            result_code: entry.result_code,
        }
    }
}

/// Turn the form's scope strings into the stored shape.
fn parse_scopes(input: ScopeInput) -> IpcResult<AppScopes> {
    let mut subtrees = std::collections::BTreeSet::new();
    for id in input.subtrees {
        subtrees.insert(
            Uuid::parse_str(&id)
                .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "that is not a page id"))?,
        );
    }
    Ok(AppScopes {
        sections: input.sections.into_iter().collect(),
        tags: input.tags.into_iter().collect(),
        subtrees,
        collections: input.collections.into_iter().collect(),
        document_folders: input.document_folders.into_iter().collect(),
    })
}

impl AppState {
    /// Run `f` with the unlocked workspace, refusing while locked.
    pub(crate) fn door_workspace<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> horus_core::Result<T>,
    ) -> IpcResult<T> {
        match self.session().with(f) {
            Some(result) => Ok(result?),
            None => Err(IpcError::locked()),
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn door_paired_apps(state: State<'_, AppState>) -> IpcResult<Vec<AppDto>> {
    state.door_workspace(|ws| {
        Ok(apps::list(ws.store().conn())?
            .iter()
            .map(AppDto::from)
            .collect())
    })
}

/// Pair a new app. The token is returned once and never stored.
#[tauri::command]
#[specta::specta]
pub async fn door_pair_app(
    state: State<'_, AppState>,
    name: String,
    scopes: ScopeInput,
    cloud_allowed: bool,
) -> IpcResult<PairedAppDto> {
    let scopes = parse_scopes(scopes)?;
    let now = horus_core::door::now_ms();
    // The vault write and the mirror write happen in the same session-held
    // closure, so a lock cannot slip between them and leave the mirror behind.
    let (app, token) = state.door_workspace(|ws| {
        let (app, token) = apps::create(ws.store().conn(), &name, scopes, cloud_allowed, now)?;
        state.mirror_app(ws, &app)?;
        Ok((app, token))
    })?;
    state.sync_door_transports();
    let mcp_command = format!(
        "claude mcp add horus -- {} --token {token}",
        mcp_helper_path()
    );
    Ok(PairedAppDto {
        app: AppDto::from(&app),
        token,
        mcp_command,
    })
}

/// The helper binary that sits next to the running Horus executable.
fn mcp_helper_path() -> String {
    if let Ok(path) = std::env::var("HORUS_MCP_BIN") {
        return path;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("horus-mcp")))
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "horus-mcp".to_owned())
}

#[tauri::command]
#[specta::specta]
pub async fn door_update_app(
    state: State<'_, AppState>,
    app_id: String,
    name: String,
    scopes: ScopeInput,
    cloud_allowed: bool,
) -> IpcResult<AppDto> {
    let id = parse_app_id(&app_id)?;
    let scopes = parse_scopes(scopes)?;
    let app = state.door_workspace(|ws| {
        let app = apps::update(
            ws.store().conn(),
            id,
            Some(&name),
            Some(scopes),
            Some(cloud_allowed),
        )?;
        state.mirror_app(ws, &app)?;
        Ok(app)
    })?;
    Ok(AppDto::from(&app))
}

/// Cut an app off. Its token stops working immediately, including for a
/// session that is already open.
#[tauri::command]
#[specta::specta]
pub async fn door_revoke_app(state: State<'_, AppState>, app_id: String) -> IpcResult<()> {
    let id = parse_app_id(&app_id)?;
    let now = horus_core::door::now_ms();
    // Revoke and mirror in one session-held closure: if the vault locks in
    // between, the call fails instead of leaving a live token in the mirror.
    state.door_workspace(|ws| {
        apps::revoke(ws.store().conn(), id, now)?;
        let revoked = apps::get(ws.store().conn(), id)?
            .ok_or_else(|| horus_core::Error::InvalidInput("no such app".into()))?;
        state.mirror_app(ws, &revoked)
    })?;
    // The transports stop when the last app goes.
    state.sync_door_transports();
    Ok(())
}

/// One app's requests, newest first, at most 200.
#[tauri::command]
#[specta::specta]
pub async fn door_app_log(
    state: State<'_, AppState>,
    app_id: String,
) -> IpcResult<Vec<LogEntryDto>> {
    let id = parse_app_id(&app_id)?;
    state.door_workspace(|ws| {
        Ok(log::for_app(ws.store().conn(), id, log::LOG_RETENTION)?
            .into_iter()
            .map(LogEntryDto::from)
            .collect())
    })
}

/// One app's Projects requests, from the plain store, newest first.
#[tauri::command]
#[specta::specta]
pub async fn door_projects_log(
    state: State<'_, AppState>,
    app_id: String,
) -> IpcResult<Vec<LogEntryDto>> {
    let id = parse_app_id(&app_id)?;
    state.with_projects(|store| {
        Ok(
            horus_core::door::projects::log_entries(store.conn(), Some(id), 200)?
                .into_iter()
                .map(LogEntryDto::from)
                .collect(),
        )
    })
}

/// Whether the door is listening, and where. The screen shows this so the owner
/// knows whether apps can reach Horus right now.
#[derive(Debug, Serialize, Type)]
pub struct DoorStatusDto {
    pub listening: bool,
    pub socket_path: Option<String>,
    pub http_port: Option<u16>,
}

#[tauri::command]
#[specta::specta]
pub async fn door_status(state: State<'_, AppState>) -> IpcResult<DoorStatusDto> {
    let (socket, port_file) = crate::door_server::paths(state.data_dir());
    let port = std::fs::read_to_string(&port_file)
        .ok()
        .and_then(|text| text.trim().parse::<u16>().ok());
    Ok(DoorStatusDto {
        listening: socket.exists(),
        socket_path: socket.exists().then(|| socket.display().to_string()),
        http_port: port,
    })
}

fn parse_app_id(id: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid app id"))
}
