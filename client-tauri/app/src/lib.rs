mod session;

use std::time::Duration;

use tailremote_client_core::store::{SavedHost, Store};
use tailremote_client_core::{FoundHost, address, lan, probe, share, tailnet};
use tauri::{AppHandle, Manager, State};

const LAN_SCAN: Duration = Duration::from_secs(3);

#[tauri::command]
fn saved_hosts(store: State<'_, Store>) -> Result<Vec<SavedHost>, String> {
    store.load()
}

#[tauri::command]
fn forget_host(store: State<'_, Store>, origin: String) -> Result<(), String> {
    store.forget(&origin)
}

/// This computer's own host addresses (with sign-in tokens), when the
/// TailRemote host runs here. `null` when it does not.
#[tauri::command]
async fn this_computer() -> Result<Option<Vec<FoundHost>>, String> {
    blocking(share::this_computer).await
}

#[tauri::command]
async fn discover_lan() -> Result<Vec<FoundHost>, String> {
    blocking(|| lan::discover(LAN_SCAN)).await?
}

/// `null` means that Tailscale is not installed.
#[tauri::command]
async fn discover_tailnet() -> Result<Option<Vec<FoundHost>>, String> {
    blocking(tailnet::discover).await?
}

#[tauri::command]
async fn check_hosts(origins: Vec<String>) -> Result<Vec<bool>, String> {
    blocking(move || probe::are_reachable(&origins)).await
}

/// Opens a session and remembers the host. Has to be async: creating a window
/// from a synchronous command deadlocks WebView2.
#[tauri::command]
async fn connect(app: AppHandle, address: String, name: String) -> Result<(), String> {
    let target = address::parse(&address)?;
    let origin = target.origin.clone();
    if !blocking(move || probe::is_reachable(&origin)).await? {
        return Err(format!(
            "No answer from {}. Check that the computer is on and that TailRemote is running.",
            target.origin
        ));
    }
    let host = app.state::<Store>().remember(&name, &target.origin)?;
    session::open(&app, &host, target.open_url).map_err(|e| format!("Could not open the session: {e}"))
}

/// The link to share for a host: its origin, plus the sign-in token when the
/// host runs on this computer and hands the token to local requests.
#[tauri::command]
async fn host_link(address: String) -> Result<String, String> {
    let target = address::parse(&address)?;
    let origin = target.origin;
    blocking(move || share::share_link(&origin)).await
}

/// QR code (SVG) for a host link, so another device can scan it and connect
/// without typing the passcode.
#[tauri::command]
fn host_qr(link: String) -> Result<String, String> {
    let target = address::parse(&link)?;
    let code = qrcode::QrCode::new(target.open_url.as_str().as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build())
}

async fn blocking<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task).await.map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_config_dir()?.join("hosts.json");
            app.manage(Store::new(path));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            saved_hosts,
            forget_host,
            this_computer,
            discover_lan,
            discover_tailnet,
            check_hosts,
            connect,
            host_link,
            host_qr
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the TailRemote client");
}
