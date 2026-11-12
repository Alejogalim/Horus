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
    "app_close_ready",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
