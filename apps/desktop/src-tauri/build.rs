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
    "vault_location",
    "vault_recover",
    "vault_change_passphrase",
    "vault_new_recovery_key",
    "vault_has_recovery_key",
    "backup_list",
    "backup_now",
    "backup_restore",
    "app_close_ready",
    "organizer_source",
    "organizer_events",
    "organizer_sync_now",
    "organizer_open_url",
    "connectors_list",
    "connector_status",
    "connector_sign_in_start",
    "connector_sign_in_status",
    "connector_sign_in_finish",
    "connector_sign_in_cancel",
    "vklass_status",
    "vklass_set_credentials",
    "vklass_sign_out",
    "connector_call",
    "inbox_status",
    "inbox_unread_total",
    "inbox_notifications",
    "inbox_messages",
    "inbox_sync_source",
    "inbox_sync_now",
    "inbox_mark_notification_seen",
    "inbox_mark_message_seen",
    "inbox_mark_all_seen",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
