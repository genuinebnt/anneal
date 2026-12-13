//! The public API, used the way a reader would: encode and decode DER, hash, derive keys, match host names.

use tls_handshake_x509_der::{
    Der, DerError, decode, encode, hex, hkdf_expand, hkdf_extract, hmac_sha256, hostname_matches,
    sha256,
};

#[test]
fn a_certificate_shaped_structure_round_trips() {
    let name = Der::Seq(vec![Der::Set(vec![Der::Seq(vec![
        Der::Oid(vec![2, 5, 4, 3]),
        Der::Utf8("www.example.com".into()),
    ])])]);
    let bytes = encode(&name);
    assert_eq!(&bytes[..2], [0x30, 26], "SEQUENCE, 26 bytes of content");
    assert_eq!(decode(&bytes), Ok(name));
}

#[test]
fn cut_input_is_an_error() {
    let bytes = encode(&Der::Octets(vec![7; 10]));
    assert_eq!(decode(&bytes[..5]), Err(DerError::Truncated));
}

#[test]
fn hmac_and_hkdf_are_deterministic_and_key_dependent() {
    assert_ne!(hmac_sha256(b"k1", b"m"), hmac_sha256(b"k2", b"m"));
    let prk = hkdf_extract(b"salt", b"input key material");
    assert_eq!(hkdf_expand(&prk, b"info", 64).len(), 64);
    assert_eq!(
        hkdf_expand(&prk, b"info", 16),
        hkdf_expand(&prk, b"info", 64)[..16]
    );
    assert_eq!(hex(&sha256(b"abc"))[..8], *"ba7816bf");
}

#[test]
fn host_names_match_case_insensitively() {
    assert!(hostname_matches("www.Example.com", "WWW.example.COM"));
    assert!(!hostname_matches("www.example.com", "example.com"));
}
