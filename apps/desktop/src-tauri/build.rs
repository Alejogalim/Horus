/// Every IPC command the webview may call. Listing them here makes Tauri
/// generate one `allow-<name>` permission per command, so the capability file
/// can grant exactly these and nothing else. Keep in sync with `lib.rs`.
const COMMANDS: &[&str] = &[
    "vault_status",
    "vault_create",
    "vault_unlock",
    "vault_lock",
    "page_list",
    "page_create",
    "page_load",
    "page_append_update",
    "page_close",
    "page_rename",
    "page_set_pinned",
    "page_trash",
    "page_restore",
    "page_purge",
    "page_trash_list",
    "project_list",
    "project_add",
    "project_remove",
    "project_entries",
    "project_summary",
    "project_git",
    "project_files",
    "project_read_text",
    "project_read_image",
    "vault_location",
    "vault_recover",
    "vault_change_passphrase",
    "vault_new_recovery_key",
    "vault_has_recovery_key",
    "backup_list",
    "backup_now",
    "backup_restore",
    "page_move",
    "search",
    "page_backlinks",
    "page_graph",
    "open_external",
    "project_open",
    "project_rename",
    "project_relink",
    "export_markdown",
    "app_close_ready",
    "inbox_status",
    "inbox_list",
    "inbox_keep",
    "inbox_discard",
    "inbox_origins",
    "inbox_suggestions",
    "inbox_accept_suggestion",
    "inbox_reject_suggestion",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
