//! A session is the host's own web UI, loaded straight from the host. That
//! keeps its same-origin checks and sign-in cookie working unchanged.

use tailremote_client_core::store::SavedHost;
use tauri::{AppHandle, Url};

/// Opens a window for the host, or brings the existing one to the front.
#[cfg(desktop)]
pub fn open(app: &AppHandle, host: &SavedHost, url: Url) -> tauri::Result<()> {
    use tauri::webview::NewWindowResponse;
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    let label = label(&host.origin);
    if let Some(window) = app.get_webview_window(&label) {
        // A pasted sign-in link has to reach the host; otherwise keep the
        // running session as it is.
        if url.path() != "/" || url.query().is_some() {
            window.navigate(url)?;
        }
        window.unminimize()?;
        return window.set_focus();
    }

    let origin = url.origin();
    let plain_http = url.scheme() == "http";
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url));
    // Browsers hide the clipboard from plain HTTP pages, which is what Direct
    // Network uses. Lift that for this one host; WebView2 still asks the user
    // before the page can read the clipboard. Different browser arguments need
    // a separate profile. Setting them drops wry's defaults, hence the first.
    #[cfg(windows)]
    let builder = if plain_http {
        builder.data_directory(app.path().app_local_data_dir()?.join("sessions").join(&label)).additional_browser_args(
            &format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --unsafely-treat-insecure-origin-as-secure={}",
                origin.ascii_serialization()
            ),
        )
    } else {
        builder
    };
    #[cfg(not(windows))]
    let _ = plain_http;
    builder
        .title(format!("{} - TailRemote", host.name))
        .inner_size(1280.0, 800.0)
        .min_inner_size(480.0, 320.0)
        // Tauri would otherwise swallow files dropped on the page, which the
        // web UI uses for uploads.
        .disable_drag_drop_handler()
        .on_navigation(move |to| to.origin() == origin || to.as_str() == "about:blank")
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    Ok(())
}

/// Phones have a single window, so the session replaces the host list.
#[cfg(mobile)]
pub fn open(app: &AppHandle, _host: &SavedHost, url: Url) -> tauri::Result<()> {
    use tauri::Manager;

    let window = app.get_webview_window("main").ok_or(tauri::Error::WindowNotFound)?;
    window.navigate(url)
}

/// Window labels allow only a few characters, so every other one is escaped.
#[cfg(desktop)]
fn label(origin: &str) -> String {
    let mut label = String::from("session-");
    for byte in origin.bytes() {
        if byte.is_ascii_alphanumeric() {
            label.push(byte as char);
        } else {
            label.push_str(&format!("_{byte:02x}"));
        }
    }
    label
}

#[cfg(all(test, desktop))]
mod tests {
    use super::label;

    #[test]
    fn labels_are_valid_and_distinct() {
        let a = label("http://10.0.0.1:7444");
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_ne!(a, label("http://10.0.0.17:444"));
        assert_ne!(a, label("https://10.0.0.1:7444"));
    }
}
