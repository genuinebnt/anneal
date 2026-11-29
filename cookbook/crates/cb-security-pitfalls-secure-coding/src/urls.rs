//! URLs a user chose. Server-side request forgery: a blocklist on the URL text, lenient address parsing, and DNS
//! rebinding, against a strict parse, an allow-list and a resolved address the caller must connect to. Then the open
//! redirect: a "local" path that a browser reads as another site.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

// ---- 6. SSRF
/// What the classic C `inet_aton` accepts (many HTTP stacks end up here): 1 to 4 parts, each decimal, octal or hex.
fn inet_aton(s: &str) -> Option<Ipv4Addr> {
    let parts: Vec<u64> = s
        .split('.')
        .map(|p| {
            let (digits, radix) = match p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
                Some(hex) => (hex, 16),
                None if p.len() > 1 && p.starts_with('0') => (&p[1..], 8),
                None => (p, 10),
            };
            digits
                .chars()
                .all(|c| c.is_digit(radix))
                .then(|| u64::from_str_radix(digits, radix).ok())
                .flatten()
        })
        .collect::<Option<_>>()?;
    let (last, head) = parts.split_last()?;
    if head.len() > 3 || head.iter().any(|&p| p > 255) || *last >= 1u64 << (8 * (4 - head.len())) {
        return None;
    }
    let high = head
        .iter()
        .enumerate()
        .fold(0u64, |acc, (i, &p)| acc | p << (24 - 8 * i));
    Some(Ipv4Addr::from(u32::try_from(high | last).ok()?))
}
/// An ALLOW rule for ordinary global unicast; everything special is refused.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_broadcast()
                || v.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        // only 2000::/3 is global unicast; mapped, loopback, ULA and link-local all fall outside it. 2002::/16 (6to4) embeds IPv4.
        IpAddr::V6(v) => {
            (v.segments()[0] & 0xe000) == 0x2000
                && v.segments()[0] != 0x2002
                && !(v.segments()[0] == 0x2001 && v.segments()[1] <= 0x01ff)
                && !(v.segments()[0] == 0x2001 && v.segments()[1] == 0x0db8)
        }
    }
}
type Resolver<'a> = &'a dyn Fn(&str) -> Vec<IpAddr>;
/// The usual blocklist on the URL STRING; returns the address the request would really reach.
pub(crate) fn vuln_fetch_target(url: &str, resolve: Resolver) -> Option<IpAddr> {
    if url.contains("127.0.0.1") || url.contains("localhost") || url.contains("169.254.169.254") {
        return None;
    }
    connect_target(url, resolve)
}
/// What a lenient HTTP client does with the same string.
pub(crate) fn connect_target(url: &str, resolve: Resolver) -> Option<IpAddr> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |x| x.1);
    if let Some(v6) = host_port.strip_prefix('[') {
        return v6
            .split(']')
            .next()?
            .parse::<Ipv6Addr>()
            .ok()
            .map(IpAddr::V6);
    }
    let host = host_port.split(':').next()?;
    inet_aton(host)
        .map(IpAddr::V4)
        .or_else(|| resolve(host).first().copied())
}
/// Strict parse, exact host allow-list, resolve ONCE, check every address, return the address to connect to (pinning).
pub(crate) fn fixed_fetch_target(
    url: &str,
    allowed_hosts: &[&str],
    resolve: Resolver,
) -> Option<IpAddr> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // no userinfo, port, brackets, escapes or backslashes: the authority must BE one of the allowed names
    if !allowed_hosts
        .iter()
        .any(|h| authority.eq_ignore_ascii_case(h))
    {
        return None;
    }
    let addresses = resolve(&authority.to_ascii_lowercase());
    (!addresses.is_empty() && addresses.iter().all(|&a| is_public(a))).then(|| addresses[0])
}

// ---- 7. open redirect
pub(crate) fn vuln_redirect(next: &str) -> Option<&str> {
    next.starts_with('/').then_some(next)
}
pub(crate) fn fixed_redirect(next: &str) -> Option<&str> {
    let local = next.starts_with('/')
        && !next.starts_with("//")
        && !next.contains('\\')
        && !next.chars().any(char::is_control);
    local.then_some(next)
}
/// A simplified model of how browsers read a Location value: tabs/newlines are removed and `\` acts like `/`.
pub(crate) fn browser_leaves_site(location: &str) -> bool {
    let s: String = location
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .map(|c| if c == '\\' { '/' } else { c })
        .collect();
    s.starts_with("//") || s.contains("://") && !s.starts_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inet_aton_reads_the_old_spellings() {
        let loopback = Some(Ipv4Addr::new(127, 0, 0, 1));
        for s in [
            "127.0.0.1",
            "127.1",
            "0x7f.1",
            "2130706433",
            "017700000001",
            "0x7F.0.0.1",
        ] {
            assert_eq!(inet_aton(s), loopback, "{s}");
        }
        for s in ["256.1.1.1", "1.2.3.4.5", "1.2.65536", "", "0x", "1..2"] {
            assert_eq!(inet_aton(s), None, "{s}");
        }
    }

    #[test]
    fn a_local_redirect_keeps_its_query_and_fragment() {
        assert_eq!(fixed_redirect("/a/b?x=1#top"), Some("/a/b?x=1#top"));
        assert!(!browser_leaves_site("/a/b?x=https://evil.example"));
    }
}
