//! JWT with HS256 (RFC 7519), from scratch: encoding, and decoding in the safe order. Shape, then an algorithm
//! ALLOW-LIST (the verifier decides, never the token), then the key by `kid`, then the signature with a constant-time
//! compare, and only then the claims (`exp`, `nbf`, `iat` with leeway, `iss`, `aud`, `sub`). A deliberately broken
//! verifier and a naive compare are here too, so the checks can show what they let through.

use serde_json::{Value, json};
use std::collections::HashMap;

use crate::crypto::{b64u_decode, b64u_encode, ct_eq, hmac_sha256};

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum JwtError {
    Malformed,
    UnsupportedAlg(String),
    UnknownKid,
    BadSignature,
    Expired,
    NotYetValid,
    WrongIssuer,
    WrongAudience,
    MissingClaim(&'static str),
}

pub(crate) struct Keyring {
    pub(crate) keys: HashMap<String, Vec<u8>>,
    pub(crate) current: String,
}

pub(crate) struct Validation {
    pub(crate) iss: String,
    pub(crate) aud: String,
    pub(crate) leeway: u64,
}

pub(crate) fn jwt_encode(kid: &str, key: &[u8], claims: &Value) -> String {
    let header = json!({ "alg": "HS256", "typ": "JWT", "kid": kid });
    let signing_input = format!(
        "{}.{}",
        b64u_encode(header.to_string().as_bytes()),
        b64u_encode(claims.to_string().as_bytes())
    );
    format!(
        "{signing_input}.{}",
        b64u_encode(&hmac_sha256(key, signing_input.as_bytes()))
    )
}

/// Decode without verifying (debugging ONLY: never make decisions from this).
pub(crate) fn jwt_peek(token: &str) -> Option<(Value, Value)> {
    let mut it = token.split('.');
    let (h, p) = (it.next()?, it.next()?);
    Some((
        serde_json::from_slice(&b64u_decode(h)?).ok()?,
        serde_json::from_slice(&b64u_decode(p)?).ok()?,
    ))
}

/// Verify in the safe order: shape -> algorithm allow-list -> key by kid -> signature -> claims.
pub(crate) fn jwt_decode(
    token: &str,
    ring: &Keyring,
    v: &Validation,
    now: u64,
) -> Result<Value, JwtError> {
    if token.len() > 4096 {
        return Err(JwtError::Malformed);
    }
    let parts: Vec<&str> = token.split('.').collect();
    let [h, p, sig] = parts[..] else {
        return Err(JwtError::Malformed);
    };
    let header: Value = b64u_decode(h)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(JwtError::Malformed)?;
    // The verifier decides the algorithm. `none`, `RS256`, `hs256` (case games) ... all rejected here.
    match header["alg"].as_str() {
        Some("HS256") => {}
        other => {
            return Err(JwtError::UnsupportedAlg(
                other.unwrap_or("<missing>").to_string(),
            ));
        }
    }
    // `kid` is attacker-controlled input: only ever a lookup key into our own map, never a path or query.
    let key = header["kid"]
        .as_str()
        .and_then(|k| ring.keys.get(k))
        .ok_or(JwtError::UnknownKid)?;
    let given = b64u_decode(sig).ok_or(JwtError::Malformed)?;
    if !ct_eq(&given, &hmac_sha256(key, format!("{h}.{p}").as_bytes())) {
        return Err(JwtError::BadSignature);
    }
    // Only now is the payload trustworthy as "issued by us"; still validate it.
    let c: Value = b64u_decode(p)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(JwtError::Malformed)?;
    let num = |n: &'static str| c[n].as_u64().ok_or(JwtError::MissingClaim(n));
    let (exp, nbf, iat) = (num("exp")?, num("nbf")?, num("iat")?);
    if now > exp + v.leeway {
        return Err(JwtError::Expired);
    }
    if now + v.leeway < nbf || now + v.leeway < iat {
        return Err(JwtError::NotYetValid);
    }
    if c["iss"].as_str() != Some(v.iss.as_str()) {
        return Err(JwtError::WrongIssuer);
    }
    let aud_ok = match &c["aud"] {
        Value::String(a) => *a == v.aud,
        Value::Array(a) => a.iter().any(|x| x.as_str() == Some(v.aud.as_str())),
        _ => false,
    };
    if !aud_ok {
        return Err(JwtError::WrongAudience);
    }
    c["sub"].as_str().ok_or(JwtError::MissingClaim("sub"))?;
    Ok(c)
}

/// A deliberately BROKEN verifier: trusts the token's own `alg` and reuses "the key" for any algorithm.
pub(crate) fn vulnerable_decode(token: &str, public_key: &[u8]) -> Option<Value> {
    let parts: Vec<&str> = token.split('.').collect();
    let header: Value = serde_json::from_slice(&b64u_decode(parts.first()?)?).ok()?;
    let ok = match header["alg"].as_str()? {
        "none" => true,
        "HS256" => ct_eq(
            &b64u_decode(parts.get(2)?)?,
            &hmac_sha256(public_key, format!("{}.{}", parts[0], parts[1]).as_bytes()),
        ),
        _ => false,
    };
    if ok {
        serde_json::from_slice(&b64u_decode(parts.get(1)?)?).ok()
    } else {
        None
    }
}

/// What a naive `==` leaks: how many leading bytes matched before the early exit.
pub(crate) fn naive_compare_steps(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Keyring, Validation, Value) {
        let ring = Keyring {
            keys: HashMap::from([("k1".to_string(), b"key-one".to_vec())]),
            current: "k1".into(),
        };
        let val = Validation {
            iss: "iss".into(),
            aud: "api".into(),
            leeway: 10,
        };
        let claims =
            json!({"iss": "iss", "sub": "ann", "aud": "api", "iat": 100, "nbf": 100, "exp": 200});
        (ring, val, claims)
    }

    #[test]
    fn a_token_is_three_unpadded_parts_and_peek_does_not_verify() {
        let (ring, _, claims) = setup();
        let t = jwt_encode("k1", &ring.keys["k1"], &claims);
        assert_eq!(t.split('.').count(), 3);
        assert!(!t.contains('='));
        let forged = jwt_encode("k1", b"someone else's key", &claims);
        let (h, p) = jwt_peek(&forged).unwrap();
        assert_eq!(
            (h["alg"].as_str(), p["sub"].as_str()),
            (Some("HS256"), Some("ann"))
        );
    }

    #[test]
    fn the_signature_is_checked_before_any_claim() {
        let (ring, val, mut claims) = setup();
        claims["exp"] = json!(0); // expired AND badly signed: the signature error wins
        let t = jwt_encode("k1", b"wrong key", &claims);
        assert_eq!(
            jwt_decode(&t, &ring, &val, 150),
            Err(JwtError::BadSignature)
        );
    }

    #[test]
    fn leeway_applies_to_both_ends_of_the_validity_window() {
        let (ring, val, claims) = setup();
        let t = jwt_encode("k1", &ring.keys["k1"], &claims);
        assert!(jwt_decode(&t, &ring, &val, 90).is_ok());
        assert_eq!(jwt_decode(&t, &ring, &val, 89), Err(JwtError::NotYetValid));
        assert!(jwt_decode(&t, &ring, &val, 210).is_ok());
        assert_eq!(jwt_decode(&t, &ring, &val, 211), Err(JwtError::Expired));
    }

    #[test]
    fn a_missing_subject_is_refused() {
        let (ring, val, mut claims) = setup();
        claims.as_object_mut().unwrap().remove("sub");
        let t = jwt_encode("k1", &ring.keys["k1"], &claims);
        assert_eq!(
            jwt_decode(&t, &ring, &val, 150),
            Err(JwtError::MissingClaim("sub"))
        );
    }
}
