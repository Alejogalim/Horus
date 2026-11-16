//! Install commands for the connector environments.
//!
//! One explicit click starts the work on its own thread; progress arrives as
//! `connector-install-progress` events and a final `connector-install-done`.
//! The webview never sends a path: it names a connector and Rust resolves the
//! folders.

use serde::Serialize;
use std::path::Path;
use tauri::{Emitter, Manager, State};

use crate::commands::{AppState, IpcResult};
use crate::connector_install::{self, InstallError, InstallGuard, InstallPaths, Progress};
use crate::error::{ErrorCode, IpcError};

/// The only connectors this build knows how to install.
const INSTALLABLE: &[&str] = &["vklass", "google"];

#[derive(Clone, Serialize)]
struct ProgressEvent {
    name: String,
    step: String,
    /// `None` marks the step starting; otherwise one output line.
    line: Option<String>,
}

#[derive(Clone, Serialize)]
struct DoneEvent {
    name: String,
    done: bool,
    error: Option<String>,
}

fn check_name(name: &str) -> IpcResult<()> {
    if INSTALLABLE.contains(&name) {
        Ok(())
    } else {
        Err(IpcError::new(
            ErrorCode::InvalidInput,
            format!("unknown connector: {name}"),
        ))
    }
}

fn busy(error: InstallError) -> IpcError {
    IpcError::new(ErrorCode::Busy, error.message)
}

/// Build one connector's Python environment under the data folder. Returns as
/// soon as the work starts; the outcome comes through the done event.
#[tauri::command]
#[specta::specta]
pub async fn connector_install(app: tauri::AppHandle, name: String) -> IpcResult<()> {
    check_name(&name)?;
    let state = app.state::<AppState>();
    if !state.connectors.is_enabled() {
        return Err(IpcError::new(
            ErrorCode::Unavailable,
            "experimental connectors are turned off",
        ));
    }
    let host = state.connectors.get(&name).ok_or_else(|| {
        IpcError::new(
            ErrorCode::InvalidInput,
            format!("unknown connector: {name}"),
        )
    })?;
    let connector_dir = host
        .paths()
        .entry
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| host.paths().entry.clone());
    let paths = InstallPaths::for_connector(&name, &connector_dir, state.data_dir());

    // Take the slot before spawning, so a second click fails at once instead of
    // racing the first install.
    let guard = InstallGuard::acquire().map_err(busy)?;

    std::thread::spawn(move || {
        let handle = app.clone();
        let progress_name = name.clone();
        let emit = move |progress: Progress| {
            let event = match progress {
                Progress::Start(step) => ProgressEvent {
                    name: progress_name.clone(),
                    step: step.id().to_owned(),
                    line: None,
                },
                Progress::Line(step, line) => ProgressEvent {
                    name: progress_name.clone(),
                    step: step.id().to_owned(),
                    line: Some(line),
                },
            };
            let _ = handle.emit("connector-install-progress", event);
        };

        let result = connector_install::install_with_guard(guard, &paths, emit);
        let error = result.err().map(|error| error.detail());
        let done = error.is_none();
        let _ = app.emit(
            "connector-install-done",
            DoneEvent {
                name: name.clone(),
                done,
                error,
            },
        );

        if done {
            // Re-run the plan-04 probe so the checklist reflects the new venv.
            if let Some(host) = app.state::<AppState>().connectors.get(&name) {
                let _ = crate::connector_check::check(host.paths());
            }
        }
    });

    Ok(())
}

/// Delete the data-folder venv. The checkout's own venv is never touched.
#[tauri::command]
#[specta::specta]
pub async fn connector_install_remove(state: State<'_, AppState>, name: String) -> IpcResult<()> {
    check_name(&name)?;
    let venv_dir = state
        .data_dir()
        .join("connectors")
        .join(&name)
        .join(".venv");
    connector_install::remove_venv(state.data_dir(), &venv_dir)
        .map_err(|error| IpcError::new(ErrorCode::Internal, error.message))
}
