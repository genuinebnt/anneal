//! The public API, used the way a reader would: the S256 code challenge of a PKCE verifier.

use oauth2_pkce_flow::pkce_challenge;

#[test]
fn the_rfc_7636_appendix_b_vector() {
    assert_eq!(
        pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn every_challenge_is_43_url_safe_characters() {
    for n in [43, 64, 128] {
        let verifier = "v".repeat(n);
        let c = pkce_challenge(&verifier);
        assert_eq!(c.len(), 43, "32 bytes of SHA-256 in unpadded base64url");
        assert!(
            c.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
    }
    assert_ne!(pkce_challenge("a"), pkce_challenge("b"));
}
