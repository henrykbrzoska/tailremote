//! Turns what a user types or pastes into the address of a TailRemote host.

use url::{Host, Url};

/// Port of the Direct Network (plain HTTP) listener.
pub const DIRECT_PORT: u16 = 7444;
/// Port published through `tailscale serve` (HTTPS).
pub const TAILNET_PORT: u16 = 7443;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// `scheme://host:port`. Safe to store: never contains a passcode.
    pub origin: String,
    /// URL to load. Keeps the passcode of a pasted sign-in link.
    pub open_url: Url,
}

/// Accepts `192.168.1.5`, `pc.local:7444`, `pc.tailnet.ts.net`, full URLs and
/// sign-in links (`http://192.168.1.5:7444/T/CODE`).
///
/// Without a scheme, `*.ts.net` names and port 7443 mean Tailscale (HTTPS) and
/// everything else means Direct Network (HTTP). A full URL is used as given.
pub fn parse(input: &str) -> Result<Target, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter an address.".into());
    }

    let mut url = if input.contains("://") {
        Url::parse(input).map_err(|_| invalid(input))?
    } else {
        parse_bare(input)?
    };

    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http:// and https:// addresses are supported.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("The address must not contain a user name or password.".into());
    }
    if url.host().is_none() {
        return Err(invalid(input));
    }

    let origin = url.origin().ascii_serialization();
    if !is_sign_in_link(&url) {
        url.set_path("/");
        url.set_query(None);
    }
    url.set_fragment(None);
    Ok(Target { origin, open_url: url })
}

fn parse_bare(input: &str) -> Result<Url, String> {
    let is_bare_ipv6 = input.parse::<std::net::Ipv6Addr>().is_ok();
    let with_scheme = if is_bare_ipv6 {
        format!("http://[{input}]")
    } else {
        format!("http://{input}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|_| invalid(input))?;

    let is_tailnet_name =
        matches!(url.host(), Some(Host::Domain(name)) if name.trim_end_matches('.').ends_with(".ts.net"));
    let tailnet = match url.port() {
        Some(port) => port == TAILNET_PORT,
        None => is_tailnet_name,
    };
    if tailnet {
        url.set_scheme("https").map_err(|()| invalid(input))?;
    }
    if url.port().is_none() {
        let port = if tailnet { TAILNET_PORT } else { DIRECT_PORT };
        url.set_port(Some(port)).map_err(|()| invalid(input))?;
    }
    Ok(url)
}

fn is_sign_in_link(url: &Url) -> bool {
    let path = url.path();
    let token_path = path
        .strip_prefix("/T/")
        .or_else(|| path.strip_prefix("/t/"))
        .is_some_and(|token| !token.is_empty() && !token.contains('/'));
    token_path || (path == "/" && url.query_pairs().any(|(key, _)| key == "token"))
}

fn invalid(input: &str) -> String {
    format!("\"{input}\" is not a valid address.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(input: &str) -> String {
        parse(input).unwrap().origin
    }

    #[test]
    fn bare_addresses_get_the_right_scheme_and_port() {
        assert_eq!(origin(" 192.168.1.5 "), "http://192.168.1.5:7444");
        assert_eq!(origin("pc.local:8000"), "http://pc.local:8000");
        assert_eq!(origin("pc.tail1234.ts.net"), "https://pc.tail1234.ts.net:7443");
        assert_eq!(origin("pc:7443"), "https://pc:7443");
        assert_eq!(origin("fe80::1"), "http://[fe80::1]:7444");
    }

    #[test]
    fn full_urls_are_used_as_given() {
        assert_eq!(origin("https://pc.example.com/x?y=1#z"), "https://pc.example.com");
        assert_eq!(parse("http://10.0.0.2:7444/x?y=1#z").unwrap().open_url.as_str(), "http://10.0.0.2:7444/");
    }

    #[test]
    fn passcode_stays_in_the_link_but_not_in_the_origin() {
        for link in ["http://10.0.0.2:7444/T/ABC234", "http://10.0.0.2:7444/?token=ABC234"] {
            let target = parse(link).unwrap();
            assert_eq!(target.open_url.as_str(), link);
            assert_eq!(target.origin, "http://10.0.0.2:7444");
        }
    }

    #[test]
    fn rejects_unusable_input() {
        for input in ["", "   ", "file:///etc/passwd", "javascript://x", "http://user:pw@pc:7444", "http://", "a b"] {
            assert!(parse(input).is_err(), "{input:?} should be rejected");
        }
    }
}
