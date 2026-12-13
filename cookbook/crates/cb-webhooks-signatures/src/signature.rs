//! The signature header, Stripe style: `t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>.<raw body>")>`. The
//! timestamp is inside the MAC, so a captured request cannot be given a fresh time. `verify` limits the header's size
//! and the number of signatures, refuses a second `t` or one that is not plain digits, then checks the MAC (against
//! every active secret, for rotation) and only then the time window.

use crate::crypto::{ct_eq, hex, hmac_sha256};

/// How far a timestamp may be from the receiver's clock, in seconds, in either direction.
pub(crate) const TOLERANCE: u64 = 300;
pub(crate) const MAX_HEADER: usize = 1024;
pub(crate) const MAX_SIGNATURES: usize = 4;

pub(crate) fn sign_header(secrets: &[&str], t: u64, body: &[u8]) -> String {
    let mut signed = format!("{t}.").into_bytes();
    signed.extend_from_slice(body);
    let mut h = format!("t={t}");
    for s in secrets {
        h.push_str(&format!(",v1={}", hex(&hmac_sha256(s.as_bytes(), &signed))));
    }
    h
}

pub(crate) fn verify(
    secrets: &[String],
    header: Option<&str>,
    raw: &[u8],
    now: u64,
) -> Result<(), &'static str> {
    const BAD: &str = "malformed signature header";
    let header = header.ok_or("missing signature header")?;
    if header.len() > MAX_HEADER {
        return Err(BAD);
    }
    let (mut t, mut sigs) = (None, vec![]);
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => {
                if t.replace(v).is_some() {
                    return Err(BAD); // exactly one `t`
                }
            }
            Some(("v1", v)) => sigs.push(v),
            _ => {}
        }
    }
    let t_text = t.ok_or(BAD)?;
    if sigs.is_empty() || sigs.len() > MAX_SIGNATURES {
        return Err(BAD);
    }
    // digits only: `parse` alone would also accept "+17"
    if !t_text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    let t: u64 = t_text.parse().map_err(|_| BAD)?;
    // the MAC covers the timestamp's text as sent, a dot, and the exact bytes of the body
    let mut signed = format!("{t_text}.").into_bytes();
    signed.extend_from_slice(raw);
    let mut ok = false;
    // an empty secret is a configuration mistake: anyone can sign with it
    for s in secrets.iter().filter(|s| !s.is_empty()) {
        let expected = hex(&hmac_sha256(s.as_bytes(), &signed));
        for got in &sigs {
            ok |= ct_eq(expected.as_bytes(), got.as_bytes()); // `|=` does not short-circuit
        }
    }
    if !ok {
        return Err("no matching signature");
    }
    // both directions: too old, and too far in the future
    if now.abs_diff(t) > TOLERANCE {
        return Err("timestamp outside tolerance");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_700_000_000;

    #[test]
    fn a_header_signed_with_two_secrets_passes_with_either() {
        let h = sign_header(&["old", "new"], T, b"{}");
        assert_eq!(h.matches(",v1=").count(), 2);
        for secret in ["old", "new"] {
            assert_eq!(verify(&[secret.to_string()], Some(&h), b"{}", T), Ok(()));
        }
        let other = vec!["third".to_string()];
        assert_eq!(
            verify(&other, Some(&h), b"{}", T),
            Err("no matching signature")
        );
    }

    #[test]
    fn one_changed_byte_of_the_body_fails() {
        let h = sign_header(&["s"], T, b"amount=50");
        let secrets = vec!["s".to_string()];
        assert_eq!(verify(&secrets, Some(&h), b"amount=50", T), Ok(()));
        assert_eq!(
            verify(&secrets, Some(&h), b"amount=51", T),
            Err("no matching signature")
        );
        assert_eq!(
            verify(&secrets, None, b"amount=50", T),
            Err("missing signature header")
        );
    }

    #[test]
    fn spaces_around_the_pairs_are_allowed() {
        let h = sign_header(&["s"], T, b"x").replace(',', " , ");
        assert_eq!(verify(&["s".to_string()], Some(&h), b"x", T), Ok(()));
    }
}
