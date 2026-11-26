mod collection_commands;
mod commands;
mod connector_check;
mod connector_host;
mod connector_install;
mod connector_install_commands;
mod document_commands;
mod door_backend;
mod door_commands;
mod door_server;
mod error;
mod hardening;
mod hardening_commands;
mod inbox_commands;
mod keys_commands;
mod polish_commands;
mod project_commands;
mod semantic_commands;
mod session;
mod transfer_commands;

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
        hardening_commands::hardening_status,
        hardening_commands::hardening_set_auto_lock,
        hardening_commands::hardening_set_lock_on_sleep,
        hardening_commands::hardening_set_close_to_tray,
        hardening_commands::hardening_activity_ping,
        hardening_commands::lock_save_done,
        hardening_commands::backup_second_folder_pick,
        hardening_commands::backup_second_folder_clear,
        hardening_commands::passphrase_strength,
        hardening_commands::experimental_get,
        hardening_commands::experimental_set,
        commands::page_move,
        commands::search,
        commands::page_backlinks,
        commands::event_backlinks,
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
        document_commands::document_list,
        document_commands::document_all,
        document_commands::document_folder_list,
        document_commands::document_create_folder,
        document_commands::document_rename_folder,
        document_commands::document_move_folder,
        document_commands::document_delete_folder,
        document_commands::document_get,
        document_commands::document_import,
        document_commands::document_export,
        document_commands::document_rename,
        document_commands::document_move,
        document_commands::document_set_private,
        document_commands::document_tag,
        document_commands::document_untag,
        document_commands::document_trash,
        document_commands::document_restore,
        document_commands::document_purge,
        document_commands::document_trash_list,
        document_commands::document_versions,
        document_commands::document_restore_version,
        document_commands::document_preview_bytes,
        document_commands::document_preview_html,
        document_commands::document_preview_table,
        document_commands::document_open_external,
        document_commands::document_done_editing,
        document_commands::document_edit_load,
        document_commands::document_edit_save,
        document_commands::document_edit_close,
        document_commands::document_sessions,
        document_commands::document_set_drop_target,
        document_commands::document_search,
        document_commands::document_semantic_search,
        document_commands::document_embed_batch,
        commands::organizer_source,
        commands::organizer_events,
        commands::organizer_events_all,
        commands::organizer_event_list,
        commands::organizer_changes,
        commands::organizer_sync_now,
        commands::organizer_open_url,
        commands::source_list,
        commands::source_set_hidden,
        commands::connectors_list,
        commands::connector_status,
        connector_check::connectors_requirements,
        connector_install_commands::connector_install,
        connector_install_commands::connector_install_remove,
        commands::connector_sign_in_start,
        commands::connector_sign_in_status,
        commands::connector_sign_in_finish,
        commands::connector_sign_in_cancel,
        commands::vklass_status,
        commands::vklass_set_credentials,
        commands::vklass_sign_out,
        commands::connector_call,
        commands::mail_status,
        commands::mail_unread_total,
        commands::mail_notifications,
        commands::mail_messages,
        commands::mail_sync_source,
        commands::mail_sync_now,
        commands::mail_mark_notification_seen,
        commands::mail_mark_message_seen,
        commands::mail_mark_all_seen,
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
            load_dev_env();
            let data_dir = data_dir(app)?;
            let connectors = Connectors::new(&connectors_root(app), &data_dir);
            // A crash or a forced quit must not leave a decrypted copy from a
            // previous run on disk.
            horus_core::domain::cleanup_open_directories(&data_dir);
            app.manage(AppState::new(
                data_dir,
                Some(app.handle().clone()),
                connectors,
            )?);
            // Start the door at launch if a mirrored app may use Projects, so
            // an agent can read them before the vault is ever unlocked.
            app.state::<AppState>().sync_door_transports();
            // The idle timer and the system lock listeners. Both lock through
            // the same path as the Lock button.
            hardening::install(app.handle());
            // The tray icon is always there: the switch decides whether the
            // close button uses it, and the menu always offers a real quit.
            setup_tray(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, event| {
                // The app is really going away: leave no listening socket or
                // port file behind. (A window that closes is not the app; a
                // tray hide is not even that.)
                if let tauri::RunEvent::Exit = event {
                    run_exit_cleanup(handle);
                }
            });
        });
    if let Err(err) = result {
        eprintln!("horus failed to start: {err}");
        std::process::exit(1);
    }
}

/// The teardown an app exit needs: end every editing session (and delete its
/// temporary copy), then take the Projects door down. Runs on `RunEvent::Exit`
/// whichever way the app got there.
fn run_exit_cleanup(handle: &tauri::AppHandle) {
    let state = handle.state::<AppState>();
    document_commands::sync_and_stop_sessions(&state);
    state.stop_door_transports();
}

/// Build the tray icon and its menu. "Show Horus" brings the window back; the
/// menu's Quit runs the normal exit, so `RunEvent::Exit` still cleans up.
/// `app.exit` triggers ExitRequested then Exit, so nothing is duplicated here.
fn setup_tray(app: &tauri::AppHandle) {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::TrayIconBuilder;

    let show = match MenuItemBuilder::with_id("tray-show", "Show Horus").build(app) {
        Ok(item) => item,
        Err(_) => return,
    };
    let menu = match MenuBuilder::new(app).items(&[&show]).quit().build() {
        Ok(menu) => menu,
        Err(_) => return,
    };
    let icon = tauri::include_image!("icons/32x32.png");
    let _ = TrayIconBuilder::with_id("horus-tray")
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "tray-show" {
                show_window(app);
            }
        })
        .build(app);
}

/// Show and focus the main window from the tray. On Linux the left click
/// opens the menu, so "Show Horus" is the way back in everywhere.
fn show_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// How long the webview gets to save its edits before a close goes through.
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// What a window close does. The tray switch hides the window and lets the
/// app keep running (the door stays reachable even while the vault is locked);
/// otherwise the usual save dance destroys it, and the app exits with it.
#[derive(Debug, PartialEq, Eq)]
enum CloseOutcome {
    HideToTray,
    CloseWindow,
}

/// The tray setting decides alone: hiding never destroys the webview, so
/// pending saves keep running, and locking still stops the connectors as it
/// always did. Tested in `hardening_commands.rs`.
fn close_outcome(close_to_tray: bool) -> CloseOutcome {
    if close_to_tray {
        CloseOutcome::HideToTray
    } else {
        CloseOutcome::CloseWindow
    }
}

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
    // With the tray switch on, a close only hides: the reminder, schedule and
    // mail loops and the Projects door keep running behind the icon.
    let hide = close_outcome(window.state::<AppState>().close_to_tray_enabled())
        == CloseOutcome::HideToTray;
    if hide {
        let _ = window.hide();
        return;
    }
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
            // While the Documents section is on top, files become documents.
            // The webview sent only a boolean; the paths come from the OS.
            if state.documents_drop_target() {
                if let Some(imported) = state.import_dropped_documents(paths) {
                    js.push_str(&format!("window.__horusDocumentsDropped?.({imported});"));
                }
                let _ = webview.eval(&js);
                return;
            }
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
    /// Every command the app registers has exactly one generated permission,
    /// the capability grants it, and `build.rs` lists it. A command without a
    /// permission would be unreachable; a permission without a command would
    /// grant nothing.
    #[test]
    fn every_command_has_exactly_one_permission() {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let build = std::fs::read_to_string(format!("{manifest}/build.rs")).unwrap();
        let start = build.find("const COMMANDS: &[&str] = &[").unwrap();
        let rest = &build[start..];
        let end = rest.find("];").unwrap();
        let commands: Vec<&str> = rest[..end]
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix('"')
                    .and_then(|line| line.strip_suffix("\","))
            })
            .collect();
        assert!(commands.len() > 100, "the list looks truncated");
        let mut unique = commands.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), commands.len(), "a command is listed twice");

        let capability =
            std::fs::read_to_string(format!("{manifest}/capabilities/default.json")).unwrap();
        let lib = std::fs::read_to_string(format!("{manifest}/src/lib.rs")).unwrap();
        for command in &commands {
            let permission = format!("{manifest}/permissions/autogenerated/{command}.toml");
            let contents = std::fs::read_to_string(&permission)
                .unwrap_or_else(|_| panic!("{command} has no permission file"));
            assert_eq!(
                contents.matches("[[permission]]").count(),
                2,
                "{command} must have one allow and one deny"
            );
            assert!(contents.contains(&format!("commands.allow = [\"{command}\"]")));
            let allowed = format!("allow-{}", command.replace('_', "-"));
            assert!(
                capability.contains(&format!("\"{allowed}\"")),
                "{command} is not granted in capabilities/default.json"
            );
            assert!(
                lib.contains(&format!("::{}", command)),
                "{command} is not registered in lib.rs"
            );
        }
        // And no generated permission is orphaned.
        let directory = format!("{manifest}/permissions/autogenerated");
        for entry in std::fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let stem = name.trim_end_matches(".toml");
            assert!(
                commands.contains(&stem),
                "permission {stem} names no command"
            );
        }
    }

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
