//! Step 1: what the program may fetch, and the check of the address text. The text is judged twice: first as sent
//! (no spaces, control bytes, backslashes or extra slashes), then as the URL parser read it. Only the parsed scheme,
//! host and port are compared with the list of allowed origins.

use std::net::IpAddr;
use std::time::Duration;

use reqwest::Url;

/// One place the program may talk to. All three parts must match.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Origin {
    pub(crate) scheme: &'static str,
    pub(crate) host: String,
    pub(crate) port: u16,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Refused {
    Text,
    Parse,
    UserInfo,
    NotListed,
    Lookup,
    Address(IpAddr),
    Redirect,
    TooManyRedirects,
    Status(u16),
    Encoded,
    TooLarge,
    TooSlow,
    Transport,
}

pub(crate) struct Policy {
    pub(crate) allowed: Vec<Origin>,
    /// Which resolved addresses may be connected to. Real programs pass `is_public`.
    pub(crate) address_ok: fn(IpAddr) -> bool,
    pub(crate) max_redirects: usize,
    pub(crate) max_bytes: usize,
    pub(crate) deadline: Duration,
}

/// Step 1: judge the text, then judge what the parser made of it.
pub(crate) fn check_url(policy: &Policy, text: &str) -> Result<Url, Refused> {
    // Refuse what different parsers read differently: spaces, control characters, non-ASCII and backslashes.
    if text.len() > 2048 || !text.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return Err(Refused::Text);
    }
    let rest = text
        .strip_prefix("http://")
        .or_else(|| text.strip_prefix("https://"))
        .ok_or(Refused::Text)?;
    if rest.starts_with('/') {
        return Err(Refused::Text); // the parser would skip extra slashes and read `http:///a` as host `a`
    }
    let url = Url::parse(text).map_err(|_| Refused::Parse)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refused::UserInfo);
    }
    // From here on only the parsed parts count. The parser may have rewritten the host (`127.1` is `127.0.0.1`).
    let host = url.host_str().ok_or(Refused::Parse)?;
    let port = url.port_or_known_default().ok_or(Refused::Parse)?;
    let listed = policy
        .allowed
        .iter()
        .any(|o| o.scheme == url.scheme() && o.host == host && o.port == port);
    if listed {
        Ok(url)
    } else {
        Err(Refused::NotListed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only_https() -> Policy {
        Policy {
            allowed: vec![Origin {
                scheme: "https",
                host: "good.test".into(),
                port: 443,
            }],
            address_ok: |_| true,
            max_redirects: 0,
            max_bytes: 0,
            deadline: Duration::ZERO,
        }
    }

    #[test]
    fn the_default_port_written_out_is_the_same_origin() {
        assert!(check_url(&only_https(), "https://good.test:443/a").is_ok());
    }

    #[test]
    fn the_same_host_over_another_scheme_is_not_listed() {
        assert_eq!(
            check_url(&only_https(), "http://good.test/"),
            Err(Refused::NotListed)
        );
    }

    #[test]
    fn a_user_and_password_before_the_host_are_refused() {
        assert_eq!(
            check_url(&only_https(), "https://a:b@good.test/"),
            Err(Refused::UserInfo)
        );
    }
}
