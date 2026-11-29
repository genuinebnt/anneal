//! Layer (c), part one: the TLS 1.3 key schedule (RFC 8446 section 7.1). HKDF-Extract and Expand-Label chain the
//! early, handshake and master secrets, and each traffic secret is bound to a TRANSCRIPT HASH of the messages so far.
//! The key exchange is a TOY: finite-field Diffie-Hellman modulo 2^61-1 instead of X25519.

use crate::crypto::{Sha256, hkdf_expand, hkdf_extract, hmac_sha256, sha256};

/// TOY key exchange: finite-field Diffie-Hellman modulo the Mersenne prime 2^61-1 (NOT secure; real TLS uses
/// X25519 or P-256). It only has to give both sides the same shared secret.
pub(crate) const P: u64 = (1u64 << 61) - 1;
fn mulmod(a: u64, b: u64) -> u64 {
    ((a as u128 * b as u128) % P as u128) as u64
}
pub(crate) fn powmod(mut b: u64, mut e: u64) -> u64 {
    let mut r = 1;
    while e > 0 {
        if e & 1 == 1 {
            r = mulmod(r, b);
        }
        b = mulmod(b, b);
        e >>= 1;
    }
    r
}
pub(crate) fn share_bytes(v: u64) -> [u8; 32] {
    let mut s = [0u8; 32];
    s[24..].copy_from_slice(&v.to_be_bytes());
    s
}
pub(crate) fn share_value(s: &[u8; 32]) -> u64 {
    u64::from_be_bytes(s[24..].try_into().unwrap()) % P
}

/// HKDF-Expand-Label (RFC 8446 section 7.1): HkdfLabel = length(u16) || "tls13 "+label (u8-prefixed) || context (u8-prefixed).
pub(crate) fn expand_label(secret: &[u8], label: &str, ctx: &[u8], len: usize) -> Vec<u8> {
    let full = format!("tls13 {label}");
    let mut info = (len as u16).to_be_bytes().to_vec();
    info.push(full.len() as u8);
    info.extend(full.as_bytes());
    info.push(ctx.len() as u8);
    info.extend(ctx);
    hkdf_expand(secret, &info, len)
}
pub(crate) fn derive_secret(secret: &[u8], label: &str, transcript_hash: &[u8; 32]) -> [u8; 32] {
    expand_label(secret, label, transcript_hash, 32)
        .try_into()
        .unwrap()
}

pub(crate) struct Keys {
    pub(crate) c_hs: [u8; 32],
    pub(crate) s_hs: [u8; 32],
    pub(crate) c_ap: [u8; 32],
    pub(crate) s_ap: [u8; 32],
    pub(crate) c_key: Vec<u8>,
    pub(crate) c_iv: Vec<u8>,
    pub(crate) s_key: Vec<u8>,
    pub(crate) s_iv: Vec<u8>,
}

/// early -> handshake secret (mixes in the DH shared secret), bound to Hash(ClientHello..ServerHello).
pub(crate) fn hs_secrets(ecdhe: &[u8; 32], th_ch_sh: &[u8; 32]) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let early = hkdf_extract(&[0u8; 32], &[0u8; 32]); // no PSK: salt and IKM are HashLen zero bytes
    let derived = derive_secret(&early, "derived", &sha256(b""));
    let hs = hkdf_extract(&derived, ecdhe);
    (
        hs,
        derive_secret(&hs, "c hs traffic", th_ch_sh),
        derive_secret(&hs, "s hs traffic", th_ch_sh),
    )
}
/// handshake -> master secret, bound to Hash(ClientHello..server Finished).
pub(crate) fn ap_secrets(
    hs: &[u8; 32],
    th_through_sfin: &[u8; 32],
) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let derived = derive_secret(hs, "derived", &sha256(b""));
    let master = hkdf_extract(&derived, &[0u8; 32]);
    (
        master,
        derive_secret(&master, "c ap traffic", th_through_sfin),
        derive_secret(&master, "s ap traffic", th_through_sfin),
    )
}
pub(crate) fn finished_mac(base: &[u8; 32], th: &[u8; 32]) -> [u8; 32] {
    hmac_sha256(&expand_label(base, "finished", b"", 32), th)
}

pub(crate) struct Transcript(Sha256);
impl Transcript {
    pub(crate) fn new() -> Self {
        Transcript(Sha256::new())
    }
    pub(crate) fn add(&mut self, m: &[u8]) {
        self.0.update(m);
    }
    pub(crate) fn hash(&self) -> [u8; 32] {
        self.0.clone().finalize() // hash of everything so far, without consuming the running state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_of_the_toy_exchange_get_the_same_secret() {
        let (g, a, b) = (3u64, 123_456_789u64, 987_654_321u64);
        let (ga, gb) = (powmod(g, a), powmod(g, b));
        assert_eq!(powmod(gb, a), powmod(ga, b));
        assert_eq!(share_value(&share_bytes(ga)), ga);
    }

    #[test]
    fn the_transcript_hash_does_not_consume_the_running_state() {
        let mut t = Transcript::new();
        t.add(b"client hello");
        let first = t.hash();
        assert_eq!(t.hash(), first);
        t.add(b"server hello");
        assert_eq!(t.hash(), sha256(b"client helloserver hello"));
    }
}
