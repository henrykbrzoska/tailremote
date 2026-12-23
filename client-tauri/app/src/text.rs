//! Commands of the shared text view.

use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tailremote_client_core::address;
use tailremote_client_core::text::{self, Config, Entry, Event, Opened, PeerStatus, TextService};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType};

use crate::blocking;

const SETTINGS_FILE: &str = "text-settings.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Settings {
    enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Keeps the reason when shared text could not start; the rest of the app
/// works without it.
pub struct Text {
    service: Result<TextService, String>,
    settings_path: PathBuf,
    listen: SocketAddr,
}

impl Text {
    pub fn start(app: &AppHandle) -> tauri::Result<Self> {
        let dir = app.path().app_config_dir()?;
        let settings_path = dir.join(SETTINGS_FILE);
        let settings = load_settings(&settings_path);
        let listen: SocketAddr = ([0, 0, 0, 0], text::PORT).into();
        let config = Config {
            dir: &dir,
            name: text::computer_name(),
            listen,
            dial_port: text::PORT,
            enabled: settings.enabled,
        };
        let app = app.clone();
        Ok(Self {
            service: TextService::start(config, move |event| notify(&app, event)),
            settings_path,
            listen,
        })
    }

    fn service(&self) -> Result<TextService, String> {
        self.service.clone()
    }

    fn enabled(&self) -> bool {
        match &self.service {
            Ok(service) => service.enabled(),
            Err(_) => false,
        }
    }

    fn set_enabled(&self, on: bool) -> Result<bool, String> {
        let service = self.service()?;
        service.set_enabled(on, self.listen)?;
        save_settings(&self.settings_path, &Settings { enabled: on })?;
        Ok(service.enabled())
    }
}

fn load_settings(path: &PathBuf) -> Settings {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
        Err(_) => Settings::default(),
    }
}

fn save_settings(path: &PathBuf, settings: &Settings) -> Result<(), String> {
    let write = || -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(settings)?)?;
        fs::rename(&temporary, path)
    };
    write().map_err(|e| format!("Could not save shared text settings: {e}"))
}

/// Only the main window hears about texts. Session windows show pages from
/// other computers and must not.
fn notify(app: &AppHandle, event: Event) {
    let Some(window) = app.get_webview_window("main") else { return };
    let _ = window.emit_to("main", "text", &event);
    #[cfg(desktop)]
    if matches!(event, Event::Received { .. } | Event::PairingRequest { .. }) {
        let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    }
}

#[tauri::command]
pub fn text_peers(text: State<'_, Text>) -> Result<Vec<PeerStatus>, String> {
    Ok(text.service()?.peers())
}

#[tauri::command]
pub fn text_history(text: State<'_, Text>, peer: String) -> Result<Vec<Entry>, String> {
    Ok(text.service()?.history(&peer))
}

#[tauri::command]
pub fn text_send(text: State<'_, Text>, peer: String, content: String) -> Result<(), String> {
    text.service()?.send(&peer, content)
}

#[tauri::command]
pub fn text_forget(text: State<'_, Text>, peer: String) -> Result<(), String> {
    text.service()?.forget(&peer)
}

/// `address` is anything the connect field accepts.
#[tauri::command]
pub async fn text_open(text: State<'_, Text>, address: String) -> Result<Opened, String> {
    let service = text.service()?;
    let target = address::parse(&address)?;
    let host = target.open_url.host_str().unwrap_or_default().trim_matches(['[', ']']).to_owned();
    blocking(move || service.open(&host)).await?
}

#[tauri::command]
pub async fn text_pair(text: State<'_, Text>, code: String) -> Result<String, String> {
    let service = text.service()?;
    blocking(move || service.pair(&code)).await?
}

#[tauri::command]
pub fn text_cancel_pairing(text: State<'_, Text>) -> Result<(), String> {
    text.service()?.cancel_pairing();
    Ok(())
}

#[tauri::command]
pub fn text_server(text: State<'_, Text>) -> Result<bool, String> {
    Ok(text.enabled())
}

#[tauri::command]
pub fn text_set_server(text: State<'_, Text>, enabled: bool) -> Result<bool, String> {
    text.set_enabled(enabled)
}
