//! Step 2: the addresses behind a host. Every address a name resolves to is checked, and one bad address refuses the
//! whole answer. An address written in the URL is checked the same way, although nothing looks it up. `is_public` is
//! the rule real programs pass: a list of special IPv4 blocks, and for IPv6 one accepted block minus its special parts.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use reqwest::Url;

use crate::policy::{Policy, Refused};

/// A name lookup the policy can be given. Tests pass a fake one.
pub(crate) trait Lookup {
    fn lookup(&self, host: &str) -> impl Future<Output = std::io::Result<Vec<IpAddr>>>;
}

/// The system's own lookup, for real programs. Nothing in this file calls it with a real name.
#[expect(
    dead_code,
    reason = "the lookup a real program passes; the checks only use the fake one"
)]
struct SystemLookup;
impl Lookup for SystemLookup {
    async fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        Ok(tokio::net::lookup_host((host, 0))
            .await?
            .map(|a| a.ip())
            .collect())
    }
}

/// Step 2: find every address behind the host, and refuse the lot if any one of them is not allowed.
pub(crate) async fn checked_addresses(
    policy: &Policy,
    resolver: &impl Lookup,
    url: &Url,
) -> Result<Vec<IpAddr>, Refused> {
    let host = url.host_str().ok_or(Refused::Parse)?;
    // An address written in the URL is never looked up, by us or by the client, so it is checked here.
    let literal = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>();
    let addresses = match literal {
        Ok(ip) => vec![ip],
        Err(_) => resolver.lookup(host).await.map_err(|_| Refused::Lookup)?,
    };
    if addresses.is_empty() {
        return Err(Refused::Lookup);
    }
    match addresses.iter().find(|ip| !(policy.address_ok)(**ip)) {
        Some(bad) => Err(Refused::Address(*bad)),
        None => Ok(addresses),
    }
}

pub(crate) fn is_public(ip: IpAddr) -> bool {
    // `::ffff:127.0.0.1` is 127.0.0.1 in IPv6 form
    match ip.to_canonical() {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let special = matches!(
        (a, b, c),
        (0 | 10 | 127, _, _)
            | (100, 64..=127, _)           // shared space behind carrier NAT
            | (169, 254, _)                // link-local, with many cloud metadata services
            | (172, 16..=31, _)
            | (192, 0, 0 | 2)
            | (192, 31, 196)
            | (192, 52, 193)
            | (192, 88, 99)
            | (192, 168, _)
            | (192, 175, 48)
            | (198, 18 | 19, _)
            | (198, 51, 100)
            | (203, 0, 113)
            | (224..=255, _, _) // multicast, reserved and broadcast
    );
    !special
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [s0, s1, ..] = ip.segments();
    // accept only global unicast, 2000::/3, and then remove the special blocks inside it
    let global_unicast = s0 & 0xe000 == 0x2000;
    let special = (s0 == 0x2001 && s1 < 0x0200) // protocol assignments, with Teredo
        || (s0 == 0x2001 && s1 == 0x0db8) // documentation
        || s0 == 0x2002 // 6to4 carries an IPv4 address inside
        || (s0 == 0x3fff && s1 < 0x1000); // documentation
    global_unicast && !special
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::policy::check_url;

    /// A resolver that fails the test if it is ever asked.
    struct NeverAsk;
    impl Lookup for NeverAsk {
        async fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
            panic!("{host} was looked up")
        }
    }

    #[tokio::test]
    async fn an_address_in_the_url_is_checked_without_a_lookup() {
        let policy = Policy {
            allowed: vec![crate::policy::Origin {
                scheme: "http",
                host: "127.0.0.1".into(),
                port: 80,
            }],
            address_ok: |_| true,
            max_redirects: 0,
            max_bytes: 0,
            deadline: Duration::ZERO,
        };
        let url = check_url(&policy, "http://127.0.0.1/").unwrap();
        let got = checked_addresses(&policy, &NeverAsk, &url).await;
        assert_eq!(got, Ok(vec![IpAddr::from([127, 0, 0, 1])]));
    }

    #[test]
    fn the_metadata_address_in_ipv6_form_is_not_public() {
        assert!(!is_public("169.254.169.254".parse().unwrap()));
        assert!(!is_public("::ffff:169.254.169.254".parse().unwrap()));
    }

    #[test]
    fn ordinary_global_ipv6_is_public() {
        assert!(is_public("2001:4860::8888".parse().unwrap()));
        assert!(!is_public("fd12::1".parse().unwrap()));
    }
}
