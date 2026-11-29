//! Layer (b), part two: host-name matching (a wildcard is only the whole leftmost label and matches exactly one label)
//! and chain validation against an injected clock: issuer == subject links, signatures, the CA flag, keyCertSign,
//! pathLenConstraint and the trust anchor.

use crate::x509::{Cert, KU_KEY_CERT_SIGN, toy_sign};

/// RFC 6125-style matching: case-insensitive; a wildcard is only allowed as the ENTIRE leftmost label, matches
/// exactly one label, and needs at least two further labels (so `*.com` never matches).
pub fn hostname_matches(pattern: &str, host: &str) -> bool {
    let (p, h) = (
        pattern.trim_end_matches('.').to_ascii_lowercase(),
        host.trim_end_matches('.').to_ascii_lowercase(),
    );
    let (pl, hl): (Vec<&str>, Vec<&str>) = (p.split('.').collect(), h.split('.').collect());
    if p.is_empty()
        || h.is_empty()
        || pl.len() != hl.len()
        || pl.iter().chain(hl.iter()).any(|l| l.is_empty())
    {
        return false;
    }
    if pl.iter().skip(1).any(|l| l.contains('*')) || hl.iter().any(|l| l.contains('*')) {
        return false;
    }
    if pl[0].contains('*') {
        return pl[0] == "*" && pl.len() >= 3 && pl[1..] == hl[1..];
    }
    pl == hl
}

fn cert_names_match(c: &Cert, host: &str) -> bool {
    if !c.san_dns.is_empty() {
        c.san_dns.iter().any(|p| hostname_matches(p, host)) // SAN present: the CN is ignored
    } else {
        c.subject.cn().is_some_and(|cn| hostname_matches(cn, host))
    }
}

pub(crate) trait Clock {
    fn now(&self) -> i64;
}
pub(crate) struct FixedClock(pub(crate) i64);
impl Clock for FixedClock {
    fn now(&self) -> i64 {
        self.0
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum ChainError {
    #[expect(
        dead_code,
        reason = "validate_chain is given parsed certificates, so it never builds this variant"
    )]
    Parse(String),
    NotYetValid(usize),
    Expired(usize),
    IssuerMismatch(usize),
    BadSignature(usize),
    NotCa(usize),
    KeyUsage(usize),
    PathLen(usize),
    UnknownRoot,
    NameMismatch,
}

/// `chain` is leaf-first; `roots` are the trust anchors. Certificate i must be issued by i+1 (the last by an anchor).
pub(crate) fn validate_chain(
    chain: &[Cert],
    roots: &[Cert],
    host: &str,
    clock: &dyn Clock,
) -> Result<(), ChainError> {
    let now = clock.now();
    let Some(leaf) = chain.first() else {
        return Err(ChainError::UnknownRoot);
    };
    if !cert_names_match(leaf, host) {
        return Err(ChainError::NameMismatch);
    }
    for (i, c) in chain.iter().enumerate() {
        if now < c.not_before {
            return Err(ChainError::NotYetValid(i));
        }
        if now > c.not_after {
            return Err(ChainError::Expired(i));
        }
        let issuer: &Cert = match chain.get(i + 1) {
            Some(next) => next,
            None => roots
                .iter()
                .find(|r| r.subject == c.issuer)
                .ok_or(ChainError::UnknownRoot)?,
        };
        if issuer.subject != c.issuer {
            return Err(ChainError::IssuerMismatch(i));
        }
        if toy_sign(&issuer.pubkey, &c.tbs) != c.signature {
            return Err(ChainError::BadSignature(i));
        }
        // The issuer must be a CA allowed to sign certificates. Its pathLenConstraint limits how many
        // intermediate CAs may follow it: those are exactly the certificates at chain indices 1..=i.
        match issuer.ca {
            Some((true, pl)) => {
                if pl.is_some_and(|p| i as u32 > p) {
                    return Err(ChainError::PathLen(i + 1));
                }
            }
            _ => return Err(ChainError::NotCa(i + 1)),
        }
        if issuer
            .key_usage
            .is_some_and(|ku| ku & KU_KEY_CERT_SIGN == 0)
        {
            return Err(ChainError::KeyUsage(i + 1));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wildcard_matches_exactly_one_leftmost_label() {
        assert!(hostname_matches("*.example.com", "WWW.example.com"));
        assert!(!hostname_matches("*.example.com", "a.b.example.com"));
        assert!(!hostname_matches("*.example.com", "example.com"));
        assert!(!hostname_matches("*.com", "example.com"), "too broad");
        assert!(
            !hostname_matches("w*.example.com", "www.example.com"),
            "only a whole label"
        );
    }
}
