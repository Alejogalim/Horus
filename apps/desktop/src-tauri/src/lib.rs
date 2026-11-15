mod commands;
mod connector_host;
mod error;
mod session;

use std::path::{Path, PathBuf};

use tauri::Manager;
use tauri_specta::{collect_commands, Builder};

use commands::AppState;
use connector_host::Connectors;

fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        commands::vault_status,
        commands::vault_create,
        commands::vault_unlock,
        commands::vault_lock,
        commands::page_list,
        commands::page_create,
        commands::page_load,
        commands::page_append_update,
        commands::page_close,
        commands::page_rename,
        commands::page_set_pinned,
        commands::page_trash,
        commands::page_restore,
        commands::page_purge,
        commands::page_trash_list,
        commands::project_list,
        commands::project_add,
        commands::project_remove,
        commands::project_entries,
        commands::vault_location,
        commands::vault_recover,
        commands::vault_change_passphrase,
        commands::vault_new_recovery_key,
        commands::vault_has_recovery_key,
        commands::backup_list,
        commands::backup_now,
        commands::backup_restore,
        commands::app_close_ready,
        commands::organizer_source,
        commands::organizer_events,
        commands::organizer_sync_now,
        commands::organizer_open_url,
        commands::connectors_list,
        commands::connector_status,
        commands::connector_sign_in_start,
        commands::connector_sign_in_status,
        commands::connector_sign_in_finish,
        commands::connector_sign_in_cancel,
        commands::vklass_status,
        commands::vklass_set_credentials,
        commands::vklass_sign_out,
        commands::connector_call,
        commands::inbox_status,
        commands::inbox_unread_total,
        commands::inbox_notifications,
        commands::inbox_messages,
        commands::inbox_sync_source,
        commands::inbox_sync_now,
        commands::inbox_mark_notification_seen,
        commands::inbox_mark_message_seen,
        commands::inbox_mark_all_seen,
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    let result = tauri::Builder::default()
        // Used from Rust only (the folder picker); the webview gets no dialog permission.
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(builder.invoke_handler())
        .on_window_event(on_window_event)
        .setup(|app| {
            load_dev_env();
            let data_dir = data_dir(app)?;
            let connectors = Connectors::new(&connectors_root(app));
            app.manage(AppState::new(data_dir, connectors));
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(err) = result {
        eprintln!("horus failed to start: {err}");
        std::process::exit(1);
    }
}

/// How long the webview gets to save its edits before a close goes through.
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// Closing the window waits for the webview to flush its debounced edits. The
/// webview answers through `app_close_ready`, so this needs no window or event
/// permission in the capability file.
fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    use std::sync::atomic::Ordering;
    use tauri::WindowEvent;

    if let WindowEvent::DragDrop(drop) = event {
        on_drag_drop(window, drop);
        return;
    }
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    api.prevent_close();
    let state = window.state::<AppState>();
    state.connectors.stop_all();
    if state.close_pending.swap(true, Ordering::SeqCst) {
        return; // already waiting for the webview
    }
    let app = window.app_handle().clone();
    let label = window.label().to_owned();
    let Some(webview) = app.get_webview_window(&label) else {
        let _ = window.destroy();
        return;
    };
    // If the page has not installed its handler (still loading), it is safe to
    // close at once: there is nothing to save.
    let js = "(window.__horusPrepareClose ?? (() => window.__TAURI_INTERNALS__.invoke('app_close_ready', { saved: true })))()";
    if webview.eval(js).is_err() {
        let _ = window.destroy();
        return;
    }
    // Backstop for a hung webview: close anyway if no answer arrives.
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_GRACE);
        if window
            .state::<AppState>()
            .close_pending
            .swap(false, Ordering::SeqCst)
        {
            let _ = window.destroy();
        }
    });
}

/// Folders dropped onto the window become projects. Rust adds them itself and
/// only tells the webview how many were added, so the webview needs no file,
/// event or drag-and-drop permission and never handles a path.
fn on_drag_drop(window: &tauri::Window, event: &tauri::DragDropEvent) {
    use tauri::DragDropEvent;

    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    let js = match event {
        DragDropEvent::Enter { .. } => "window.__horusDrag?.(true)".to_owned(),
        DragDropEvent::Leave => "window.__horusDrag?.(false)".to_owned(),
        DragDropEvent::Drop { paths, .. } => {
            match window.state::<AppState>().add_dropped_folders(paths) {
                Some(added) => format!("window.__horusDropped?.({added})"),
                // Locked: nothing is added.
                None => "window.__horusDrag?.(false)".to_owned(),
            }
        }
        _ => return,
    };
    let _ = webview.eval(js);
}

fn data_dir(app: &tauri::App) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    // Debug builds can point at a throwaway vault.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("HORUS_DATA_DIR") {
        return Ok(dir.into());
    }
    Ok(app.path().app_data_dir()?)
}

/// Development builds use the checkout's connectors; a packaged build would
/// carry them under the app's resources. `HORUS_<NAME>_CONNECTOR_DIR` overrides
/// each connector.
fn connectors_root(app: &tauri::App) -> PathBuf {
    #[cfg(debug_assertions)]
    {
        let _ = app;
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../connectors")
    }
    #[cfg(not(debug_assertions))]
    {
        app.path()
            .resource_dir()
            .map(|dir| dir.join("connectors"))
            .unwrap_or_default()
    }
}

/// `cargo tauri dev` runs from the checkout, where `.env` holds local connector
/// paths. Production reads only the real environment.
#[cfg(debug_assertions)]
fn load_dev_env() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.env");
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || std::env::var_os(key).is_some() {
            continue;
        }
        let value = value.trim().trim_matches('"').trim_matches('\'');
        std::env::set_var(key, value);
    }
}

#[cfg(not(debug_assertions))]
fn load_dev_env() {}

#[cfg(test)]
mod tests {
    /// Regenerates `src/lib/bindings.ts` (committed). Run with
    /// `cargo test -p horus-desktop`; CI fails if the file then differs.
    #[test]
    fn export_typescript_bindings() {
        super::specta_builder()
            .export(
                specta_typescript::Typescript::default(),
                concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bindings.ts"),
            )
            .expect("failed to export TypeScript bindings");
    }
}
