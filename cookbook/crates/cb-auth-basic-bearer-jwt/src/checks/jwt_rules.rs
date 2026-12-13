//! Section 1, with no server: the JWT validation rules and the classic attacks (`alg:none`, algorithm confusion, a
//! tampered payload, expiry, audience and issuer, `kid` rotation), and the timing leak of a naive compare.

use serde_json::{Value, json};
use std::collections::HashMap;

use super::forge;
use crate::crypto::{b64u_encode, ct_eq, hex, hmac_sha256};
use crate::jwt::{
    JwtError, Keyring, Validation, jwt_decode, jwt_encode, jwt_peek, naive_compare_steps,
    vulnerable_decode,
};
use crate::service::T0;
use crate::transcript::title;

pub fn jwt_unit_tests() {
    title("JWT: validation rules and attacks (pure, injectable clock)");
    let mut ring = Keyring {
        keys: HashMap::new(),
        current: "k1".into(),
    };
    ring.keys
        .insert("k1".into(), b"first-signing-key-32-bytes-long!".to_vec());
    let val = Validation {
        iss: "https://auth.cookbook.test".into(),
        aud: "cookbook-api".into(),
        leeway: 30,
    };
    let claims = json!({ "iss": val.iss, "sub": "ann", "aud": "cookbook-api", "iat": T0, "nbf": T0, "exp": T0 + 900, "scope": "read" });
    let good = jwt_encode("k1", &ring.keys["k1"], &claims);
    let (h, p) = jwt_peek(&good).unwrap();
    println!(
        "token   : {}\nheader  : {h}\npayload : {p}",
        good.replacen(good.split('.').nth(2).unwrap(), "<sig>", 1)
    );
    assert!(
        good.split('.').all(|s| !s.contains('=')),
        "base64url without padding"
    );
    // RFC 7515 appendix A.1 style sanity: HMAC test vector for the primitive itself
    assert_eq!(
        hex(&hmac_sha256(
            b"key",
            b"The quick brown fox jumps over the lazy dog"
        )),
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
    );

    let dec = |t: &str, now: u64| jwt_decode(t, &ring, &val, now);
    let show = |what: &str, r: &Result<Value, JwtError>| {
        println!(
            "{what:<44} => {}",
            match r {
                Ok(_) => "ACCEPTED".to_string(),
                Err(e) => format!("rejected {e:?}"),
            }
        )
    };
    let r = dec(&good, T0 + 10);
    show("valid token", &r);
    assert_eq!(r.unwrap()["sub"], "ann");

    let none_tok = forge(
        json!({"alg": "none", "typ": "JWT"}),
        &json!({ "iss": val.iss, "sub": "root", "aud": "cookbook-api", "iat": T0, "nbf": T0, "exp": T0 + 900, "scope": "read admin" }),
        "",
    );
    let r = dec(&none_tok, T0 + 10);
    show("alg:none, empty signature", &r);
    assert_eq!(r, Err(JwtError::UnsupportedAlg("none".into())));
    for variant in ["None", "NONE", "nOnE", "hs256", "RS256", "ES256"] {
        let t = forge(json!({"alg": variant}), &claims, "AAAA");
        assert!(
            matches!(dec(&t, T0), Err(JwtError::UnsupportedAlg(_))),
            "{variant}"
        );
    }
    assert!(
        matches!(
            dec(&forge(json!({"typ": "JWT"}), &claims, "AAAA"), T0),
            Err(JwtError::UnsupportedAlg(_))
        ),
        "missing alg"
    );

    // algorithm confusion: attacker knows only the PUBLIC key and signs HS256 with it as the secret
    let public_key = b"-----BEGIN PUBLIC KEY----- (pretend RSA public key, which is public) -----END PUBLIC KEY-----";
    let evil_claims = json!({ "iss": val.iss, "sub": "root", "aud": "cookbook-api", "iat": T0, "nbf": T0, "exp": T0 + 900, "scope": "read admin" });
    let confusion = jwt_encode("k1", public_key, &evil_claims);
    assert!(
        vulnerable_decode(&confusion, public_key).is_some(),
        "the broken verifier is fooled by HS256-with-public-key"
    );
    assert!(
        vulnerable_decode(&none_tok, public_key).is_some(),
        "...and by alg none"
    );
    let r = dec(&confusion, T0 + 10);
    show("algorithm confusion (HMAC keyed with pubkey)", &r);
    assert_eq!(
        r,
        Err(JwtError::BadSignature),
        "our verifier only ever uses its own secret for HS256"
    );

    // tampered payload keeps the old signature
    let parts: Vec<&str> = good.split('.').collect();
    let evil_payload = b64u_encode(evil_claims.to_string().as_bytes());
    let tampered = format!("{}.{evil_payload}.{}", parts[0], parts[2]);
    let r = dec(&tampered, T0 + 10);
    show("tampered payload (sub=root, scope+admin)", &r);
    assert_eq!(r, Err(JwtError::BadSignature));

    // time rules with leeway 30s
    let r = dec(&good, T0 + 900 + 30);
    show("expired by exactly leeway (still ok)", &r);
    assert!(r.is_ok());
    let r = dec(&good, T0 + 900 + 31);
    show("expired beyond leeway", &r);
    assert_eq!(r, Err(JwtError::Expired));
    let future = jwt_encode(
        "k1",
        &ring.keys["k1"],
        &json!({ "iss": val.iss, "sub": "ann", "aud": "cookbook-api", "iat": T0, "nbf": T0 + 600, "exp": T0 + 1200 }),
    );
    assert_eq!(dec(&future, T0 + 100), Err(JwtError::NotYetValid));
    assert!(
        dec(&future, T0 + 575).is_ok(),
        "leeway tolerates clock skew on nbf"
    );
    show("nbf in the future", &dec(&future, T0 + 100));

    // audience / issuer / missing claims
    let mut c2 = claims.clone();
    c2["aud"] = json!("other-api");
    assert_eq!(
        dec(&jwt_encode("k1", &ring.keys["k1"], &c2), T0),
        Err(JwtError::WrongAudience)
    );
    show(
        "aud = other-api",
        &dec(&jwt_encode("k1", &ring.keys["k1"], &c2), T0),
    );
    c2["aud"] = json!(["x", "cookbook-api"]);
    assert!(
        dec(&jwt_encode("k1", &ring.keys["k1"], &c2), T0).is_ok(),
        "aud may be an array containing us"
    );
    c2["iss"] = json!("https://evil.test");
    assert_eq!(
        dec(&jwt_encode("k1", &ring.keys["k1"], &c2), T0),
        Err(JwtError::WrongIssuer)
    );
    let mut c3 = claims.clone();
    c3.as_object_mut().unwrap().remove("exp");
    assert_eq!(
        dec(&jwt_encode("k1", &ring.keys["k1"], &c3), T0),
        Err(JwtError::MissingClaim("exp")),
        "tokens without exp are refused"
    );
    for bad in ["", "a.b", "a.b.c.d", "!!!.???.***", &"x".repeat(5000)] {
        assert_eq!(dec(bad, T0), Err(JwtError::Malformed), "{bad:.20}");
    }

    // kid rotation
    ring.keys
        .insert("k2".into(), b"second-signing-key-32-bytes-lng".to_vec());
    ring.current = "k2".into();
    let new_tok = jwt_encode(&ring.current, &ring.keys["k2"], &claims);
    assert!(
        jwt_decode(&good, &ring, &val, T0).is_ok(),
        "overlap: old tokens (kid k1) still verify"
    );
    assert!(
        jwt_decode(&new_tok, &ring, &val, T0).is_ok(),
        "new tokens (kid k2) verify"
    );
    ring.keys.remove("k1");
    assert_eq!(
        jwt_decode(&good, &ring, &val, T0),
        Err(JwtError::UnknownKid),
        "k1 retired"
    );
    assert!(jwt_decode(&new_tok, &ring, &val, T0).is_ok());
    let evil_kid = forge(
        json!({"alg": "HS256", "kid": "../../etc/passwd"}),
        &claims,
        "AAAA",
    );
    assert_eq!(
        jwt_decode(&evil_kid, &ring, &val, T0),
        Err(JwtError::UnknownKid)
    );
    println!("kid rotation: k1+k2 overlap, then k1 retired => old tokens UnknownKid");

    // timing
    let sig = hmac_sha256(b"k", b"m");
    let mut guess = [0u8; 32];
    let mut steps = vec![];
    for correct_prefix in [0usize, 8, 16, 31] {
        guess[..correct_prefix].copy_from_slice(&sig[..correct_prefix]);
        guess[correct_prefix..].fill(sig[correct_prefix].wrapping_add(1));
        steps.push(naive_compare_steps(&sig, &guess));
        assert!(!ct_eq(&sig, &guess));
    }
    println!(
        "naive == inspects {steps:?} bytes as the guessed prefix grows 0,8,16,31 -> a timing oracle; ct_eq always scans all 32\n"
    );
    assert_eq!(steps, vec![1, 9, 17, 32]);
}
