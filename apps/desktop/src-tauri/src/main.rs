#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // On NVIDIA drivers under Wayland, WebKitGTK's GPU renderer dies with
    // "Error 71 (Protocol error) dispatching to Wayland display" because of
    // the driver's explicit-sync support. Turning explicit sync off avoids the
    // crash and keeps GPU rendering; turning the GPU renderer off instead
    // (WEBKIT_DISABLE_DMABUF_RENDERER) also works but makes the UI slow. The
    // variable is ignored by other drivers. Must run before any thread starts.
    #[cfg(target_os = "linux")]
    if std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
        std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1");
    }

    horus_desktop_lib::run();
}
