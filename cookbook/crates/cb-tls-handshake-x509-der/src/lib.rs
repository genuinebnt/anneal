//! RECIPE 433 (network): ASN.1 DER, an X.509 certificate parser and chain validator, and a model of the TLS 1.3 handshake with its HKDF key schedule
//! LEVEL: advanced
//! Use in: TLS libraries (rustls/webpki), certificate tooling (openssl x509, step-ca), mTLS and service identity, protocol debugging.   Run: cargo run --release -p cb-tls-handshake-x509-der
//!
//! WHAT: three layers, bottom up.
//!  (a) ASN.1 DER (ITU-T X.690): every value is TAG | LENGTH | VALUE. DER is the canonical subset of BER:
//!      definite lengths only, the SHORTEST length encoding, minimal INTEGERs, BOOLEAN TRUE = 0xFF, BIT STRING
//!      padding bits zero. Canonical matters because signatures are computed over the exact bytes: if a value could be
//!      encoded two ways, an attacker could re-encode without breaking the signature (a classic source of
//!      certificate-parsing bugs). The decoder here is STRICT (rejects non-minimal lengths, indefinite lengths,
//!      non-minimal integers, bad OIDs, depth over 12, trailing bytes) and an encoder is its inverse: 2000 random
//!      structures round-trip, re-encoding is byte-identical, and 30,000 random/mutated inputs never panic it.
//!  (b) X.509 (RFC 5280): a certificate is SEQUENCE { tbsCertificate, signatureAlgorithm, signatureValue }.
//!      We ASSEMBLE one by hand with the encoder (version, serial, issuer/subject RDNs, validity, SubjectPublicKeyInfo,
//!      extensions basicConstraints / keyUsage / subjectAltName), parse it back, match host names (wildcard only as
//!      the whole leftmost label and matching exactly one label), check validity against an INJECTED clock, and walk a
//!      chain (issuer == subject links, signatures, CA flag, keyCertSign, pathLenConstraint, trust anchor).
//!      SIGNATURES ARE A TOY: real X.509 uses RSA or ECDSA/EdDSA (see examples/cryptography/modular_arithmetic_dh_rsa.rs
//!      for RSA). Here "signature = HMAC-SHA256(issuer public bytes, tbs)", which anyone can forge: it only
//!      demonstrates WHERE verification sits in the algorithm and that any bit flip in the TBS breaks it.
//!  (c) TLS 1.3 (RFC 8446): the message flow ClientHello -> ServerHello -> {EncryptedExtensions, Certificate,
//!      CertificateVerify, Finished} -> client Finished, with the real KEY SCHEDULE: HKDF-Extract/Expand-Label
//!      chains early -> handshake -> master secret, each traffic secret bound to a TRANSCRIPT HASH of all messages
//!      so far. Finished = HMAC(finished_key, transcript hash), so any changed bit anywhere in the handshake makes the
//!      peers disagree and the handshake fails. Modelled: message framing/parsing, key schedule, certificate
//!      verification inside the handshake. Replaced by toys: the key exchange (finite-field DH mod 2^61-1 instead of
//!      X25519/ECDHE), the signature (see above), and record protection (real TLS encrypts every message after
//!      ServerHello with AEAD under the traffic keys, see chacha20_poly1305.rs; omitted). Not modelled: HelloRetry,
//!      PSK/0-RTT, tickets, alerts, extensions beyond the few needed.
//!
//! COMMON USES: every HTTPS connection; mTLS between services; certificate pinning and expiry monitoring;
//! reading `openssl x509 -text` output (this is what it decodes); building private CAs; understanding why
//! "certificate verify failed" happens (name mismatch vs expiry vs unknown issuer vs path length).
//! Read: RFC 8446 (TLS 1.3) https://www.rfc-editor.org/rfc/rfc8446 ; RFC 5280 (X.509 profile)
//! https://www.rfc-editor.org/rfc/rfc5280 ; ITU-T X.690 (BER/DER) https://www.itu.int/rec/T-REC-X.690 ;
//! RFC 8448 (example TLS 1.3 traces) https://www.rfc-editor.org/rfc/rfc8448 ; RFC 5869 (HKDF) https://www.rfc-editor.org/rfc/rfc5869

// Read the modules bottom up, as the header does: crypto (the hashes everything uses), then layer (a) der and time,
// layer (b) x509 and chain, and layer (c) key_schedule, messages and handshake. Each layer uses only the ones below it.
mod chain; // (b) host names and chain validation
mod crypto; // SHA-256, HMAC, HKDF
mod der; // (a) the strict DER decoder and its encoder
mod handshake; // (c) a full handshake with a man in the middle
mod key_schedule; // (c) HKDF-Expand-Label, the secrets, the transcript hash
mod messages; // (c) handshake message framing, building and parsing
mod time; // UTCTime and GeneralizedTime
mod x509; // (b) issuing and parsing certificates

pub mod checks;
mod corpus; // the PKI and the random DER the checks start from

pub use chain::hostname_matches;
pub use crypto::{hex, hkdf_expand, hkdf_extract, hmac_sha256, sha256};
pub use der::{Der, DerError, decode, encode};

/// A small seeded xorshift generator: random DER for the checks, and the randoms and key shares of each handshake.
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub(crate) fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}
