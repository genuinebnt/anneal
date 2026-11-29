//! A private (browser-like) client cache with an injectable clock in seconds. A fresh entry (`max-age`) is used with
//! no request at all. A stale or `no-cache` entry is revalidated with its ETag, and a 304 keeps the stored body.
//! `no-store` and any answer other than 200 are never kept.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
struct Entry {
    etag: Option<String>,
    body: bytes::Bytes,
    stored_at: u64,
    max_age: u64,
    no_cache: bool,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Src {
    Fresh,
    Revalidated,
    Network,
}

#[derive(Default, Debug, PartialEq)]
pub(crate) struct Cc {
    pub(crate) max_age: Option<u64>,
    pub(crate) no_cache: bool,
    pub(crate) no_store: bool,
    pub(crate) private: bool,
    pub(crate) public: bool,
    pub(crate) immutable: bool,
    pub(crate) must_revalidate: bool,
}

pub(crate) fn parse_cc(v: &str) -> Cc {
    let mut cc = Cc::default();
    for d in v.split(',').map(|d| d.trim().to_ascii_lowercase()) {
        match d.split_once('=').unwrap_or((d.as_str(), "")) {
            // delta-seconds is digits only (RFC 9111 1.2.2): `str::parse` would also take "+5"
            ("max-age", n) if n.bytes().all(|b| b.is_ascii_digit()) => cc.max_age = n.parse().ok(),
            ("max-age", _) => cc.max_age = None,
            ("no-cache", _) => cc.no_cache = true,
            ("no-store", _) => cc.no_store = true,
            ("private", _) => cc.private = true,
            ("public", _) => cc.public = true,
            ("immutable", _) => cc.immutable = true,
            ("must-revalidate", _) => cc.must_revalidate = true,
            _ => {}
        }
    }
    cc
}

/// A private (browser-like) cache with an injectable clock (seconds).
pub(crate) struct HttpCache {
    c: reqwest::Client,
    now: Arc<AtomicU64>,
    map: HashMap<String, Entry>,
}

impl HttpCache {
    pub(crate) fn new(c: reqwest::Client, now: Arc<AtomicU64>) -> HttpCache {
        HttpCache {
            c,
            now,
            map: HashMap::new(),
        }
    }

    /// Whether an entry for `url` is kept.
    pub(crate) fn is_stored(&self, url: &str) -> bool {
        self.map.contains_key(url)
    }

    pub(crate) async fn get(&mut self, url: &str) -> (bytes::Bytes, Src) {
        let now = self.now.load(Ordering::SeqCst);
        if let Some(e) = self.map.get(url)
            && !e.no_cache
            && now.saturating_sub(e.stored_at) < e.max_age
        {
            return (e.body.clone(), Src::Fresh); // zero network traffic
        }
        let mut rb = self.c.get(url);
        if let Some(t) = self.map.get(url).and_then(|e| e.etag.clone()) {
            rb = rb.header("if-none-match", t);
        }
        let resp = rb.send().await.unwrap();
        let has_cc = resp.headers().contains_key("cache-control");
        let cc = parse_cc(
            resp.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok())
                .unwrap_or(""),
        );
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if resp.status() == 304 {
            let e = self.map.get_mut(url).expect("304 without a stored entry");
            e.stored_at = now;
            // a header the 304 does not send stays as stored; one it does send replaces the old one
            if has_cc {
                e.max_age = cc.max_age.unwrap_or(0);
                e.no_cache = cc.no_cache;
            }
            return (e.body.clone(), Src::Revalidated);
        }
        let ok = resp.status() == 200;
        let body = resp.bytes().await.unwrap();
        // this small cache keeps only 200 responses: an error page must not become "the resource"
        if cc.no_store || !ok {
            self.map.remove(url);
        } else {
            let max_age = cc.max_age.unwrap_or(0);
            self.map.insert(
                url.to_string(),
                Entry {
                    etag,
                    body: body.clone(),
                    stored_at: now,
                    max_age,
                    no_cache: cc.no_cache,
                },
            );
        }
        (body, Src::Network)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives_ignore_case_spaces_and_unknown_names() {
        let cc = parse_cc(" Max-Age=10 ,  NO-CACHE, stale-while-revalidate=5");
        assert_eq!(cc.max_age, Some(10));
        assert!(cc.no_cache && !cc.no_store);
        assert_eq!(parse_cc("max-age=soon").max_age, None);
        assert_eq!(
            parse_cc("max-age=+5").max_age,
            None,
            "a sign is not a digit"
        );
        assert_eq!(parse_cc(""), Cc::default());
    }
}
