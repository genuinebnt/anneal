//! The service's state and its authentication pieces: users with salted password hashes, API keys and opaque tokens
//! stored HASHED, the key ring, and the `Claims` extractor. A handler that takes `Claims` cannot run unauthenticated.
//! 401 means "I do not know who you are" and always carries `WWW-Authenticate`.

use axum::{
    extract::{FromRequestParts, State},
    http::{StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::crypto::{hex, sha256};
use crate::jwt::{JwtError, Keyring, Validation, jwt_decode, jwt_encode};

pub(crate) struct App {
    pub(crate) now: Arc<AtomicU64>,
    pub(crate) ring: Mutex<Keyring>,
    pub(crate) val: Validation,
    pub(crate) users: HashMap<&'static str, (&'static str, String)>, // user -> (salt, sha256(salt:pw) hex)
    pub(crate) api_keys: HashMap<String, (&'static str, Vec<&'static str>)>, // sha256(key) -> (owner, scopes)
    pub(crate) opaque: HashMap<String, &'static str>, // sha256(token) -> user
    pub(crate) refresh: Mutex<HashMap<String, (String, u32, bool)>>, // sha256(rt) -> (user, family, consumed)
    pub(crate) revoked_families: Mutex<Vec<u32>>,
    pub(crate) log: Mutex<Vec<String>>,
}

pub(crate) const T0: u64 = 1_700_000_000;
pub(crate) const API_KEY: &str = "ck_test_0123456789abcdef0123456789abcdef";
pub(crate) const OPAQUE: &str = "pat_9f8e7d6c5b4a39281706f5e4d3c2b1a0";

pub(crate) fn pw_hash(salt: &str, pw: &str) -> String {
    hex(&sha256(format!("{salt}:{pw}").as_bytes())) // real systems: argon2id/scrypt, not one SHA-256
}

impl App {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
    pub(crate) fn issue(&self, user: &str, scope: &str, aud: &str, ttl: u64) -> String {
        let r = self.ring.lock().unwrap();
        let claims = json!({ "iss": self.val.iss, "sub": user, "aud": aud, "iat": self.now(), "nbf": self.now(), "exp": self.now() + ttl, "scope": scope });
        jwt_encode(&r.current, &r.keys[&r.current], &claims)
    }
}

pub(crate) type St = State<Arc<App>>;

pub(crate) fn challenge(scheme: &str, extra: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, format!("{scheme} {extra}"))],
        "unauthorized",
    )
        .into_response()
}

pub(crate) fn auth_header(parts_headers: &axum::http::HeaderMap) -> Option<(String, String)> {
    let v = parts_headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, cred) = v.split_once(' ')?;
    Some((scheme.to_ascii_lowercase(), cred.trim().to_string())) // scheme names are case-insensitive
}

/// Validated JWT claims, as an extractor: handlers that take `Claims` cannot run unauthenticated.
pub(crate) struct Claims(pub(crate) Value);

impl FromRequestParts<Arc<App>> for Claims {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Response> {
        let Some((_, token)) = auth_header(&parts.headers).filter(|(s, _)| s == "bearer") else {
            return Err(challenge("Bearer", "realm=\"api\"")); // no credentials: bare challenge, no error code
        };
        let res = jwt_decode(&token, &app.ring.lock().unwrap(), &app.val, app.now());
        match res {
            Ok(c) => Ok(Claims(c)),
            Err(e) => {
                app.log.lock().unwrap().push(format!("jwt rejected: {e:?}")); // precise reason: server side only
                let desc = if e == JwtError::Expired {
                    "token expired"
                } else {
                    "invalid token"
                };
                Err(challenge(
                    "Bearer",
                    &format!(
                        "realm=\"api\", error=\"invalid_token\", error_description=\"{desc}\""
                    ),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scheme_name_is_case_insensitive_and_the_credentials_are_trimmed() {
        let mut h = axum::http::HeaderMap::new();
        h.insert(header::AUTHORIZATION, "BEARER   tok123 ".parse().unwrap());
        assert_eq!(auth_header(&h), Some(("bearer".into(), "tok123".into())));
        h.insert(header::AUTHORIZATION, "garbage".parse().unwrap());
        assert_eq!(auth_header(&h), None, "no space, no scheme");
    }

    #[test]
    fn a_401_always_carries_its_challenge() {
        let r = challenge("Basic", "realm=\"x\"");
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(r.headers()[header::WWW_AUTHENTICATE], "Basic realm=\"x\"");
    }

    #[test]
    fn the_same_password_hashes_differently_under_another_salt() {
        assert_ne!(pw_hash("s1", "pw"), pw_hash("s2", "pw"));
        assert_eq!(pw_hash("s1", "pw"), pw_hash("s1", "pw"));
    }
}
