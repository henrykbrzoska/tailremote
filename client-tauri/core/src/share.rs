//! Share links with the host's sign-in token, for QR codes and copying.
//!
//! The host only hands its token to local requests: `GET /api/status` with
//! `Host: 127.0.0.1:<port>` and the `X-TailRemote-Local` header holding the
//! key from `local.key` next to the host settings. So a token link can only
//! be built for a host running on this same computer; for remote hosts the
//! plain origin is returned.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use url::Url;

use crate::address;
use crate::FoundHost;

const TIMEOUT: Duration = Duration::from_secs(3);
const LOCAL_KEY_HEADER: &str = "X-TailRemote-Local";
/// Port of the host's local API (loopback only), same as its CLI uses.
const LOCAL_API_PORT: u16 = 17581;

#[derive(Deserialize)]
struct Status {
    direct: Option<Direct>,
}

#[derive(Deserialize)]
struct Direct {
    #[serde(default)]
    #[serde(rename = "shareUrls")]
    share_urls: Vec<String>,
    #[serde(default)]
    addresses: Vec<DirectAddress>,
}

#[derive(Deserialize)]
struct DirectAddress {
    #[serde(default)]
    label: String,
    #[serde(default)]
    url: String,
    #[serde(default, rename = "shareUrl")]
    share_url: String,
}

/// This computer as a host, when the TailRemote host runs here and Direct
/// Network is on: one entry per address, with the sign-in token in `origin`
/// (a share link), so QR/Copy link work without typing the passcode.
pub fn this_computer() -> Option<Vec<FoundHost>> {
    let key = read_local_key()?;
    let status: Status = serde_json::from_slice(&get_status(LOCAL_API_PORT, &key)?).ok()?;
    let direct = status.direct?;
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    let hosts: Vec<FoundHost> = direct
        .addresses
        .into_iter()
        .filter_map(|a| {
            let link = if !a.share_url.is_empty() { a.share_url } else { a.url };
            let origin = address::parse(&link).ok()?.origin;
            let detail = if a.label.is_empty() { origin.clone() } else { a.label };
            Some(FoundHost { name: name.clone(), os: detail, origin })
        })
        .collect();
    (!hosts.is_empty()).then_some(hosts)
}

/// The share link for `origin`: with the sign-in token when the host runs on
/// this computer and gives it up, otherwise the plain origin.
pub fn share_link(origin: &str) -> String {
    local_share_url(origin).unwrap_or_else(|| origin.to_owned())
}

fn local_share_url(origin: &str) -> Option<String> {
    let url = Url::parse(origin).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?;
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]");
    let key = read_local_key()?;
    let status: Status = serde_json::from_slice(&get_status(LOCAL_API_PORT, &key)?).ok()?;
    let urls = status.direct?.share_urls;
    if is_loopback {
        // Any share URL reaches this host; prefer the exact origin.
        return urls
            .iter()
            .find(|u| address::parse(u).map(|t| t.origin) == Ok(origin.to_owned()))
            .or_else(|| urls.first())
            .cloned();
    }
    // A LAN/VPN address of this computer: only its own share URL matches.
    urls.iter()
        .find(|u| address::parse(u).map(|t| t.origin) == Ok(origin.to_owned()))
        .cloned()
}

fn get_status(port: u16, key: &str) -> Option<Vec<u8>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    write!(
        stream,
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\n{LOCAL_KEY_HEADER}: {key}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let split = text.find("\r\n\r\n")?;
    let (head, body) = text.split_at(split + 4);
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    // The host may answer chunked; dechunk when needed.
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        dechunk(body.as_bytes())
    } else {
        Some(body.as_bytes().to_vec())
    }
}

fn dechunk(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = data;
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..line_end]).ok()?.trim(), 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if rest.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

/// Reads the host's local key: `%ProgramData%\TailRemote\local.key` on
/// Windows, `~/.local/share/tailremote/local.key` on Linux,
/// `~/Library/Application Support/TailRemote/local.key` on macOS.
fn read_local_key() -> Option<String> {
    let path = local_key_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let key = raw.trim();
    let valid = key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| key.to_owned())
}

fn local_key_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let program_data = std::env::var_os("ProgramData")?;
        Some(PathBuf::from(program_data).join("TailRemote").join("local.key"))
    }
    #[cfg(target_os = "linux")]
    {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?;
        Some(data.join("tailremote").join("local.key"))
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("TailRemote")
                .join("local.key"),
        )
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_hosts_get_no_token_link() {
        assert_eq!(share_link("http://192.168.1.5:7444"), "http://192.168.1.5:7444");
        assert_eq!(share_link("https://pc.x.ts.net:7443"), "https://pc.x.ts.net:7443");
    }

    #[test]
    fn dechunk_reads_chunked_bodies() {
        assert_eq!(dechunk(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n").unwrap(), b"Wikipedia");
        assert_eq!(dechunk(b"zz\r\nnope"), None);
    }
}
