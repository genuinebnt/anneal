//! Steps 3 to 5: the fetch. Each hop gets a new client pinned to the addresses that were just checked, with no proxy,
//! no automatic redirects and no decoders. A redirect is read by hand and must pass every check again. The body is
//! counted as it arrives, and one deadline covers the whole chain.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use reqwest::dns::{Name, Resolve, Resolving};
use reqwest::header::{CONTENT_ENCODING, LOCATION};
use reqwest::{Client, Url, redirect};

use crate::addresses::{Lookup, checked_addresses};
use crate::policy::{Policy, Refused, check_url};

/// A resolver that answers nothing. Only the pinned addresses can be used for a name.
pub(crate) struct NoLookups;
impl Resolve for NoLookups {
    fn resolve(&self, _: Name) -> Resolving {
        Box::pin(async { Err("this client may not look up names".into()) })
    }
}

/// Step 3: a client that connects only to the addresses that were checked.
pub(crate) fn pinned_client(host: &str, addresses: &[IpAddr]) -> Result<Client, Refused> {
    // port 0 means: use the port in the URL
    let pins: Vec<SocketAddr> = addresses.iter().map(|ip| SocketAddr::new(*ip, 0)).collect();
    Client::builder()
        .no_proxy() // a proxy would look the name up itself, so the pins would not apply
        .redirect(redirect::Policy::none())
        // no decoder may unpack the body, even if another part of a build switches one on
        .no_gzip()
        .no_brotli()
        .no_zstd()
        .no_deflate()
        .dns_resolver(Arc::new(NoLookups))
        .resolve_to_addrs(host, &pins)
        .build()
        .map_err(|_| Refused::Transport)
}

/// Where a redirect leads. The result is only text: it still has to pass `check_url`.
pub(crate) fn redirect_target(from: &Url, location: &str) -> Result<String, Refused> {
    // judge the header as sent: `join` would quietly remove tabs and turn `\` into `/`
    if !location.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return Err(Refused::Redirect);
    }
    let next = from.join(location).map_err(|_| Refused::Redirect)?;
    if from.scheme() == "https" && next.scheme() != "https" {
        return Err(Refused::Redirect);
    }
    Ok(next.into())
}

async fn fetch_hops(
    policy: &Policy,
    resolver: &impl Lookup,
    start: &str,
) -> Result<Vec<u8>, Refused> {
    let mut text = start.to_string();
    for _hop in 0..=policy.max_redirects {
        // every hop gets all the checks, not only the first
        let url = check_url(policy, &text)?;
        let addresses = checked_addresses(policy, resolver, &url).await?;
        let client = pinned_client(url.host_str().ok_or(Refused::Parse)?, &addresses)?;
        let mut response = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| Refused::Transport)?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(Refused::Redirect)?;
            text = redirect_target(&url, location)?;
            continue;
        }
        if status != 200 {
            return Err(Refused::Status(status));
        }
        if response
            .headers()
            .get(CONTENT_ENCODING)
            .is_some_and(|v| v != "identity")
        {
            return Err(Refused::Encoded);
        }
        // the announced length can refuse early, but only the count of real bytes can accept
        if response
            .content_length()
            .is_some_and(|n| n > policy.max_bytes as u64)
        {
            return Err(Refused::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Refused::Transport)? {
            if chunk.len() > policy.max_bytes - body.len() {
                return Err(Refused::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(body);
    }
    Err(Refused::TooManyRedirects)
}

/// One time limit around everything: lookups, connections, every redirect and the body.
pub(crate) async fn fetch(
    policy: &Policy,
    resolver: &impl Lookup,
    url: &str,
) -> Result<Vec<u8>, Refused> {
    tokio::time::timeout(policy.deadline, fetch_hops(policy, resolver, url))
        .await
        .unwrap_or(Err(Refused::TooSlow))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_to_another_host_is_only_text_until_it_is_checked() {
        let from = Url::parse("https://good.test/a").unwrap();
        assert_eq!(
            redirect_target(&from, "https://evil.test/x"),
            Ok("https://evil.test/x".to_string())
        );
    }

    #[test]
    fn http_may_move_up_to_https_but_never_down() {
        let plain = Url::parse("http://good.test/").unwrap();
        assert_eq!(
            redirect_target(&plain, "https://good.test/"),
            Ok("https://good.test/".to_string())
        );
        let secure = Url::parse("https://good.test/").unwrap();
        assert_eq!(
            redirect_target(&secure, "http://good.test/"),
            Err(Refused::Redirect)
        );
    }

    #[test]
    fn a_pinned_client_takes_ipv4_and_ipv6_addresses() {
        let pins = ["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()];
        assert!(pinned_client("good.test", &pins).is_ok());
    }
}
