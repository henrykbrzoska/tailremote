//! Finds hosts that advertise `_tailremote._tcp` on the local network.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};

use crate::{FoundHost, address};

const SERVICE: &str = "_tailremote._tcp.local.";

/// Listens for `duration` and returns every host that answered.
pub fn discover(duration: Duration) -> Result<Vec<FoundHost>, String> {
    let daemon = ServiceDaemon::new().map_err(|e| format!("Local network discovery failed: {e}"))?;
    let events = daemon
        .browse(SERVICE)
        .map_err(|e| format!("Local network discovery failed: {e}"))?;

    let mut found = BTreeMap::new();
    let deadline = Instant::now() + duration;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(event) = events.recv_timeout(left) else { break };
        if let ServiceEvent::ServiceResolved(service) = event {
            let txt = |key: &str| service.txt_properties.get_property_val_str(key).map(str::to_owned);
            if let Some(host) = from_txt(txt) {
                found.insert(host.origin.clone(), host);
            }
        }
    }
    let _ = daemon.shutdown();
    Ok(found.into_values().collect())
}

/// Hosts publish either a complete `url` or `host` + `port` + `scheme`.
/// Anyone on the network can send these, so the result goes through the same
/// validation as typed input and a passcode in the URL is dropped.
fn from_txt(txt: impl Fn(&str) -> Option<String>) -> Option<FoundHost> {
    let get = |key: &str| txt(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let url = match get("url") {
        Some(url) => url,
        None => {
            let port: u16 = get("port")?.parse().ok()?;
            let scheme = get("scheme").unwrap_or_else(|| "http".into());
            format!("{scheme}://{}:{port}", get("host")?)
        }
    };
    let origin = address::parse(&url).ok()?.origin;
    Some(FoundHost {
        name: get("name").unwrap_or_else(|| origin.clone()),
        os: get("os").unwrap_or_default(),
        origin,
        share_link: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(pairs: &[(&str, &str)]) -> Option<FoundHost> {
        from_txt(|key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn reads_both_txt_layouts() {
        let parts = host(&[("name", "PC"), ("os", "Windows"), ("host", "10.0.0.2"), ("port", "7444"), ("scheme", "http")]);
        assert_eq!(
            parts,
            Some(FoundHost { name: "PC".into(), os: "Windows".into(), origin: "http://10.0.0.2:7444".into(), share_link: String::new() })
        );
        let url = host(&[("name", "PC"), ("url", "https://pc.x.ts.net:7443")]).unwrap();
        assert_eq!(url.origin, "https://pc.x.ts.net:7443");
    }

    #[test]
    fn ignores_malformed_records() {
        assert_eq!(host(&[("name", "PC")]), None);
        assert_eq!(host(&[("host", "10.0.0.2"), ("port", "99999")]), None);
        assert_eq!(host(&[("url", "file:///c:/windows")]), None);
    }
}
