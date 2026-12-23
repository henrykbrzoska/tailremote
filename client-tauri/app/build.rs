fn main() {
    // Listing the commands puts them under Tauri's access control. Only
    // capabilities/main.json grants them, so pages served by a remote host
    // cannot call into the app.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "saved_hosts",
        "forget_host",
        "discover_lan",
        "discover_tailnet",
        "check_hosts",
        "connect",
        "text_peers",
        "text_history",
        "text_send",
        "text_forget",
        "text_open",
        "text_pair",
        "text_cancel_pairing",
        "text_server",
        "text_set_server",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to run the Tauri build script");
}
