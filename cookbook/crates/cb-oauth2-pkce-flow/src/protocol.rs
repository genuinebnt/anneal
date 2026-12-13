//! What all three servers share: the client id and the lifetimes, the PKCE challenge
//! (`base64url(SHA-256(verifier))`), percent-encoding, the seeded token generator, and the response builders. Every
//! OAuth error is `{"error", "error_description"}` with `Cache-Control: no-store`.
//!
//! The tokens are opaque and the PRNG is a fixed-seed xorshift only so that the output is reproducible. Real code uses
//! an OS CSPRNG.

use axum::{body::Body, response::Response};
use serde_json::{Value, json};

use crate::crypto::{b64e, sha256};

pub(crate) const CODE_TTL: u64 = 60;
pub(crate) const AT_TTL: u64 = 600;
pub(crate) const CLIENT_ID: &str = "forge-notes-app";

pub fn pkce_challenge(verifier: &str) -> String {
    b64e(&sha256(verifier.as_bytes()))
}
pub(crate) fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
pub(crate) fn rand_b64(rng: &mut u64, n: usize) -> String {
    let bytes: Vec<u8> = (0..n)
        .map(|_| {
            *rng ^= *rng << 13;
            *rng ^= *rng >> 7;
            *rng ^= *rng << 17;
            (*rng >> 24) as u8
        })
        .collect();
    b64e(&bytes)
}
pub(crate) fn json_resp(status: u16, headers: &[(&str, String)], body: Value) -> Response {
    let mut b = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, v);
    }
    b.body(Body::from(body.to_string())).unwrap()
}
pub(crate) fn redirect(to: &str, extra: &[(&str, String)]) -> Response {
    let mut b = Response::builder()
        .status(302)
        .header("location", to)
        .header("cache-control", "no-store");
    for (k, v) in extra {
        b = b.header(*k, v);
    }
    b.body(Body::empty()).unwrap()
}
pub(crate) fn oerr(status: u16, code: &str, desc: &str) -> Response {
    json_resp(
        status,
        &[
            ("cache-control", "no-store".into()),
            ("pragma", "no-cache".into()),
        ],
        json!({"error": code, "error_description": desc}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding_keeps_only_unreserved_characters() {
        assert_eq!(
            pct("notes:read notes:write"),
            "notes%3Aread%20notes%3Awrite"
        );
        assert_eq!(pct("a-b._~Z9"), "a-b._~Z9");
        assert_eq!(pct("http://x/cb?q=1"), "http%3A%2F%2Fx%2Fcb%3Fq%3D1");
    }

    #[test]
    fn the_seeded_generator_is_reproducible_and_moves_on() {
        let (mut a, mut b) = (7u64, 7u64);
        let first = rand_b64(&mut a, 24);
        assert_eq!(first, rand_b64(&mut b, 24));
        assert_eq!(first.len(), 32, "24 bytes are 32 base64url characters");
        assert_ne!(first, rand_b64(&mut a, 24));
    }

    #[test]
    fn oauth_errors_are_never_cached() {
        let r = oerr(400, "invalid_grant", "nope");
        assert_eq!(r.status(), 400);
        assert_eq!(r.headers()["cache-control"], "no-store");
        assert_eq!(r.headers()["pragma"], "no-cache");
    }
}
