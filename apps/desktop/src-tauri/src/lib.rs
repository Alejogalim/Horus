mod collection_commands;
mod commands;
mod door_backend;
mod door_commands;
mod door_server;
mod error;
mod inbox_commands;
mod keys_commands;
mod polish_commands;
mod project_commands;
mod semantic_commands;
mod session;
mod transfer_commands;

use tauri::Manager;
use tauri_specta::{collect_commands, Builder};

use commands::AppState;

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
        commands::project_summary,
        commands::project_git,
        commands::project_files,
        commands::project_read_text,
        commands::project_read_image,
        commands::vault_location,
        commands::vault_recover,
        commands::vault_change_passphrase,
        commands::vault_new_recovery_key,
        commands::vault_has_recovery_key,
        commands::backup_list,
        commands::backup_now,
        commands::backup_restore,
        commands::page_move,
        commands::search,
        commands::page_backlinks,
        commands::page_graph,
        commands::open_external,
        commands::project_open,
        commands::project_rename,
        commands::project_relink,
        commands::export_markdown,
        transfer_commands::export_pages_markdown,
        transfer_commands::import_markdown_folder,
        commands::app_close_ready,
        commands::page_set_private,
        door_commands::door_paired_apps,
        door_commands::door_pair_app,
        door_commands::door_update_app,
        door_commands::door_revoke_app,
        door_commands::door_app_log,
        door_commands::door_projects_log,
        door_commands::door_status,
        polish_commands::page_move_ordered,
        polish_commands::page_set_icon,
        polish_commands::tag_list,
        polish_commands::tag_pages,
        polish_commands::template_list,
        polish_commands::template_save,
        polish_commands::template_create,
        polish_commands::template_delete,
        polish_commands::daily_note,
        polish_commands::quick_capture,
        inbox_commands::inbox_status,
        inbox_commands::inbox_list,
        inbox_commands::inbox_keep,
        inbox_commands::inbox_discard,
        inbox_commands::inbox_origins,
        inbox_commands::inbox_suggestions,
        inbox_commands::inbox_accept_suggestion,
        inbox_commands::inbox_reject_suggestion,
        collection_commands::collection_list,
        collection_commands::collection_create,
        collection_commands::collection_update,
        collection_commands::collection_delete,
        collection_commands::collection_field_list,
        collection_commands::collection_field_create,
        collection_commands::collection_field_update,
        collection_commands::collection_field_reorder,
        collection_commands::collection_field_delete,
        collection_commands::collection_entry_create,
        collection_commands::collection_entry_list,
        collection_commands::collection_entry_get,
        collection_commands::collection_entry_set_value,
        collection_commands::collection_entry_set_values,
        collection_commands::collection_entry_delete,
        collection_commands::collection_relations,
        collection_commands::collection_view_list,
        collection_commands::collection_view_create,
        collection_commands::collection_view_update,
        collection_commands::collection_view_delete,
        collection_commands::collection_csv_pick,
        collection_commands::collection_csv_import,
        semantic_commands::semantic_status,
        semantic_commands::semantic_prepare,
        semantic_commands::semantic_download_model,
        semantic_commands::semantic_refresh_batch,
        semantic_commands::semantic_search,
        semantic_commands::semantic_rebuild,
        project_commands::project_content,
        project_commands::project_note_add,
        project_commands::project_pending_tours,
        project_commands::project_accept_tour,
        project_commands::project_reject_tour,
        project_commands::project_cross_graph,
        keys_commands::key_list,
        keys_commands::key_trash_list,
        keys_commands::key_get,
        keys_commands::key_create,
        keys_commands::key_update,
        keys_commands::key_reveal,
        keys_commands::key_copy_secret,
        keys_commands::key_delete,
        keys_commands::key_restore,
        keys_commands::key_purge,
        keys_commands::key_search,
        keys_commands::key_generate,
        keys_commands::key_check_breach,
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    let result = tauri::Builder::default()
        // Used from Rust only (the folder picker); the webview gets no dialog permission.
        .plugin(tauri_plugin_dialog::init())
        // Used from Rust only (copy a secret to the clipboard); the webview
        // gets no clipboard permission.
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(builder.invoke_handler())
        .on_window_event(on_window_event)
        .setup(|app| {
            let data_dir = data_dir(app)?;
            app.manage(AppState::new(data_dir, Some(app.handle().clone()))?);
            // Start the door at launch if a mirrored app may use Projects, so
            // an agent can read them before the vault is ever unlocked.
            app.state::<AppState>().sync_door_transports();
            Ok(())
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, event| {
                // The app is really going away: leave no listening socket or
                // port file behind. (A window that closes is not the app.)
                if let tauri::RunEvent::Exit = event {
                    handle.state::<AppState>().stop_door_transports();
                }
            });
        });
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

/// Folders dropped onto the window become projects, pictures (PNG, JPEG, GIF,
/// WebP up to 1.5 MB) go into the open page at the drop point, and anything
/// else is ignored. Rust reads the files itself, so the webview needs no file,
/// event or drag-and-drop permission and never handles a path.
fn on_drag_drop(window: &tauri::Window, event: &tauri::DragDropEvent) {
    use tauri::DragDropEvent;

    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    let mut js = String::new();
    match event {
        DragDropEvent::Enter { .. } => js.push_str("window.__horusDrag?.(true)"),
        DragDropEvent::Leave => js.push_str("window.__horusDrag?.(false)"),
        DragDropEvent::Drop { paths, position } => {
            js.push_str("window.__horusDrag?.(false);");
            let state = window.state::<AppState>();
            let mut folders_added = None;
            if paths.iter().any(|path| path.is_dir()) {
                folders_added = state.add_dropped_folders(paths);
                if let Some(added) = folders_added {
                    js.push_str(&format!("window.__horusDropped?.({added});"));
                }
            }
            // The event position is physical pixels from the window's top-left.
            let scale = window.scale_factor().unwrap_or(1.0);
            let point = position.to_logical::<f64>(scale);
            let mut images = 0;
            for path in paths.iter().filter(|path| path.is_file()) {
                if let Some((name, src)) = state.dropped_image(path) {
                    let payload = serde_json::json!({
                        "src": src,
                        "name": name,
                        "x": point.x,
                        "y": point.y,
                    });
                    js.push_str(&format!("window.__horusDropImage?.({payload});"));
                    images += 1;
                }
            }
            // Nothing usable was dropped: explain what is accepted.
            if folders_added.is_none() && images == 0 && state.is_unlocked() {
                js.push_str("window.__horusDropped?.(0);");
            }
        }
        _ => return,
    }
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
