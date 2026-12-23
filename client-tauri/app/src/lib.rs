mod session;
mod text;

use std::time::Duration;

use tailremote_client_core::store::{SavedHost, Store};
use tailremote_client_core::{FoundHost, address, lan, probe, tailnet};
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

async fn blocking<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task).await.map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_config_dir()?.join("hosts.json");
            app.manage(Store::new(path));
            app.manage(text::Text::start(app.handle())?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            saved_hosts,
            forget_host,
            discover_lan,
            discover_tailnet,
            check_hosts,
            connect,
            text::text_peers,
            text::text_history,
            text::text_send,
            text::text_forget,
            text::text_open,
            text::text_pair,
            text::text_cancel_pairing,
            text::text_server,
            text::text_set_server
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the TailRemote client");
}
