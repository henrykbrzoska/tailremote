//! Finds hosts among the computers of the user's tailnet.

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use std::{io, thread};

use serde::Deserialize;

use crate::address::TAILNET_PORT;
use crate::{FoundHost, probe};

const STATUS_TIMEOUT: Duration = Duration::from_secs(8);

const BINARIES: &[&str] = &[
    // The Android app of Tailscale has no command line.
    #[cfg(not(target_os = "android"))]
    "tailscale",
    #[cfg(windows)]
    r"C:\Program Files\Tailscale\tailscale.exe",
    #[cfg(target_os = "macos")]
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    #[cfg(target_os = "macos")]
    "/usr/local/bin/tailscale",
    #[cfg(target_os = "macos")]
    "/opt/homebrew/bin/tailscale",
];

/// Online computers of the tailnet that accept connections on the TailRemote
/// port. `None` means that Tailscale is not installed.
pub fn discover() -> Result<Option<Vec<FoundHost>>, String> {
    let Some(json) = read_status()? else { return Ok(None) };
    let candidates = parse_status(&json)?;
    let origins: Vec<_> = candidates.iter().map(|h| h.origin.as_str()).collect();
    let reachable = probe::are_reachable(&origins);
    let hosts = candidates.into_iter().zip(reachable).filter_map(|(host, up)| up.then_some(host));
    Ok(Some(hosts.collect()))
}

fn read_status() -> Result<Option<Vec<u8>>, String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(run_status());
    });
    receiver
        .recv_timeout(STATUS_TIMEOUT)
        .map_err(|_| "Tailscale did not respond.".to_owned())?
}

fn run_status() -> Result<Option<Vec<u8>>, String> {
    for binary in BINARIES {
        let mut command = Command::new(binary);
        command.args(["status", "--json"]).stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match command.output() {
            Ok(output) if output.status.success() => return Ok(Some(output.stdout)),
            Ok(output) => {
                let message = String::from_utf8_lossy(&output.stderr);
                return Err(format!("Tailscale: {}", message.trim()));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Could not run Tailscale: {e}")),
        }
    }
    Ok(None)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Status {
    backend_state: String,
    #[serde(default)]
    peer: Option<HashMap<String, Peer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
struct Peer {
    #[serde(rename = "DNSName")]
    dns_name: String,
    host_name: String,
    #[serde(rename = "OS")]
    os: String,
    online: bool,
}

fn parse_status(json: &[u8]) -> Result<Vec<FoundHost>, String> {
    let status: Status =
        serde_json::from_slice(json).map_err(|e| format!("Unexpected response from Tailscale: {e}"))?;
    if status.backend_state != "Running" {
        return Err("Tailscale is not connected.".into());
    }
    let mut hosts: Vec<_> = status
        .peer
        .unwrap_or_default()
        .into_values()
        .filter(|p| p.online && matches!(p.os.as_str(), "windows" | "macOS" | "linux"))
        .filter_map(|p| {
            let dns = p.dns_name.trim_end_matches('.');
            (!dns.is_empty()).then(|| FoundHost {
                name: if p.host_name.is_empty() { dns.to_owned() } else { p.host_name },
                os: p.os,
                // The host only accepts its MagicDNS name, not the 100.x address.
                origin: format!("https://{dns}:{TAILNET_PORT}"),
                share_link: String::new(),
            })
        })
        .collect();
    hosts.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_online_computers_only() {
        let json = br#"{"BackendState":"Running","Peer":{
            "a":{"DNSName":"pc.x.ts.net.","HostName":"PC","OS":"windows","Online":true},
            "b":{"DNSName":"off.x.ts.net.","HostName":"Off","OS":"linux","Online":false},
            "c":{"DNSName":"phone.x.ts.net.","HostName":"Phone","OS":"android","Online":true},
            "d":{"DNSName":"","HostName":"NoDns","OS":"linux","Online":true},
            "e":{"DNSName":"mac.x.ts.net.","HostName":"Mac","OS":"macOS","Online":true}}}"#;
        let hosts = parse_status(json).unwrap();
        let origins: Vec<_> = hosts.iter().map(|h| h.origin.as_str()).collect();
        assert_eq!(origins, ["https://mac.x.ts.net:7443", "https://pc.x.ts.net:7443"]);
    }

    #[test]
    fn handles_a_tailnet_without_peers_and_a_stopped_client() {
        assert_eq!(parse_status(br#"{"BackendState":"Running","Peer":null}"#).unwrap(), []);
        assert!(parse_status(br#"{"BackendState":"Stopped"}"#).is_err());
    }
}
