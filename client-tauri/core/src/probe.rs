//! Checks whether hosts accept connections.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use url::Url;

const TIMEOUT: Duration = Duration::from_millis(1500);

/// True when something accepts TCP connections at `origin`.
pub fn is_reachable(origin: &str) -> bool {
    let Ok(url) = Url::parse(origin) else { return false };
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let Ok(addrs) = (host, port).to_socket_addrs() else { return false };
    addrs.into_iter().any(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).is_ok())
}

/// Checks all origins in parallel; results keep the input order.
pub fn are_reachable<S: AsRef<str> + Sync>(origins: &[S]) -> Vec<bool> {
    std::thread::scope(|scope| {
        let checks: Vec<_> = origins
            .iter()
            .map(|origin| scope.spawn(|| is_reachable(origin.as_ref())))
            .collect();
        checks.into_iter().map(|check| check.join().unwrap_or(false)).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn tells_open_and_closed_ports_apart() {
        let open = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = |l: &TcpListener| format!("http://{}", l.local_addr().unwrap());
        let origins = [origin(&closed), origin(&open), "nonsense".to_owned()];
        drop(closed);
        assert_eq!(are_reachable(&origins), [false, true, false]);
    }
}
