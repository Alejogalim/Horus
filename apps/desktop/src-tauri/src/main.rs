#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // WebKitGTK's DMABUF renderer aborts with "Error 71 (Protocol error)
    // dispatching to Wayland display" on several Wayland compositor and GPU
    // driver combinations. Fall back to the shared-memory renderer unless the
    // user has chosen a setting themselves. Must run before any thread starts.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    horus_desktop_lib::run();
}
