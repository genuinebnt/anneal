//! Signed cookies, CSRF tokens and server-side sessions.
//!
//! A signed value is `value.base64url(HMAC-SHA256(secret, value))`, checked with a constant-time compare. The CSRF
//! token is an HMAC of the session id, so it is bound to one session. A session id is 256 random bits; the store
//! enforces an idle and an absolute timeout, and ROTATES the id on login so a planted id is useless.

use std::collections::HashMap;

use crate::crypto::{b64u_decode, b64u_encode, ct_eq, hex, hmac_sha256, random_bytes};

pub(crate) fn sign_value(secret: &[u8], v: &str) -> String {
    format!("{v}.{}", b64u_encode(&hmac_sha256(secret, v.as_bytes())))
}

pub(crate) fn verify_value<'a>(secret: &[u8], signed: &'a str) -> Option<&'a str> {
    let (v, sig) = signed.rsplit_once('.')?;
    let got = b64u_decode(sig)?;
    ct_eq(&got, &hmac_sha256(secret, v.as_bytes())).then_some(v)
}

pub(crate) fn csrf_token(secret: &[u8], sid: &str) -> String {
    b64u_encode(&hmac_sha256(secret, format!("csrf:{sid}").as_bytes()))
}

// ---------------------------------------------------------------- sessions
pub(crate) struct Session {
    pub(crate) user: Option<String>,
    created: u64,
    last_seen: u64,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Why {
    Missing,
    IdleExpired,
    AbsoluteExpired,
}

pub(crate) struct Sessions {
    pub(crate) map: HashMap<String, Session>,
    pub(crate) idle: u64,
    pub(crate) absolute: u64,
}

impl Sessions {
    pub(crate) fn create(&mut self, user: Option<String>, now: u64) -> String {
        let id = hex(&random_bytes(32));
        self.map.insert(
            id.clone(),
            Session {
                user,
                created: now,
                last_seen: now,
            },
        );
        id
    }
    /// Look up and touch a session, enforcing both timeouts.
    pub(crate) fn get(&mut self, id: &str, now: u64) -> Result<&mut Session, Why> {
        let s = self.map.get(id).ok_or(Why::Missing)?;
        let why = if now - s.last_seen > self.idle {
            Some(Why::IdleExpired)
        } else if now - s.created > self.absolute {
            Some(Why::AbsoluteExpired)
        } else {
            None
        };
        if let Some(w) = why {
            self.map.remove(id);
            return Err(w);
        }
        let s = self.map.get_mut(id).unwrap();
        s.last_seen = now;
        Ok(s)
    }
    /// Privilege change (login): issue a NEW id and destroy the old one, so a planted id is useless.
    pub(crate) fn rotate(&mut self, old: Option<&str>, user: &str, now: u64) -> String {
        if let Some(o) = old {
            self.map.remove(o);
        }
        self.create(Some(user.to_string()), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_value_may_contain_dots_and_needs_its_signature() {
        let s = sign_value(b"k", "a.b.c");
        assert_eq!(
            verify_value(b"k", &s),
            Some("a.b.c"),
            "the LAST dot splits off the signature"
        );
        assert_eq!(verify_value(b"k", "a.b.c"), None);
    }

    #[test]
    fn a_csrf_token_belongs_to_one_session() {
        assert_eq!(csrf_token(b"k", "sid1"), csrf_token(b"k", "sid1"));
        assert_ne!(csrf_token(b"k", "sid1"), csrf_token(b"k", "sid2"));
        assert_ne!(csrf_token(b"k", "sid1"), csrf_token(b"other", "sid1"));
    }
}
