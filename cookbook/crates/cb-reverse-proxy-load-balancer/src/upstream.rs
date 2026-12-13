//! The proxy's view of its upstreams: per-backend counters and health, the forwarding mode, the hop-by-hop header
//! list, and the health logic. Passive: three failures in a row eject a backend for a while (on an injectable
//! clock). Active: two bad probes take it out, two good ones bring it back.

use axum::{body::Body, http::HeaderMap, response::Response};
use reqwest::Client;
use serde_json::json;
use std::{
    net::IpAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

use crate::strategy::{Strategy, View};

pub(crate) struct B {
    pub(crate) name: String,
    pub(crate) base: String,
    pub(crate) weight: u32,
    pub(crate) active: AtomicU32,
    pub(crate) healthy: AtomicBool,
    pub(crate) fails: AtomicU32,
    pub(crate) ejected_until: AtomicU64,
    pub(crate) ok_streak: AtomicU32,
    pub(crate) bad_streak: AtomicU32,
    pub(crate) tries: AtomicU32,
}
pub(crate) struct Guard(pub(crate) Arc<B>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, SeqCst);
    }
}
#[derive(Clone)]
pub(crate) enum Fwd {
    Overwrite,
    TrustedProxies(Vec<IpAddr>),
}
pub(crate) struct Px {
    pub(crate) c: Client,
    pub(crate) bs: Vec<Arc<B>>,
    pub(crate) strat: Mutex<Arc<dyn Strategy>>,
    pub(crate) clock: Arc<AtomicU64>, // ms, injectable
    pub(crate) fwd: Mutex<Fwd>,
    pub(crate) timeout_ms: AtomicU64,
    pub(crate) rid: AtomicU32,
    pub(crate) eject_ms: u64,
}
pub(crate) const HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "proxy-connection",
];
pub(crate) fn strip_hop(h: &HeaderMap) -> HeaderMap {
    let named: Vec<String> = h
        .get_all("connection")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().to_ascii_lowercase())
        .collect();
    let mut out = HeaderMap::new();
    for (k, v) in h {
        if !HOP.contains(&k.as_str()) && !named.iter().any(|n| n == k.as_str()) {
            out.append(k.clone(), v.clone());
        }
    }
    out
}
pub(crate) fn is_idempotent(m: &str) -> bool {
    matches!(m, "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS")
}
pub(crate) fn valid_rid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
/// What a backend should do: walk the chain from the right, skipping hops we operate; the first untrusted address is the client.
pub fn real_client_ip(xff: &str, trusted: &[IpAddr]) -> Option<IpAddr> {
    xff.split(',')
        .rev()
        .filter_map(|s| s.trim().parse::<IpAddr>().ok())
        .find(|ip| !trusted.contains(ip))
}

impl Px {
    pub(crate) fn now(&self) -> u64 {
        self.clock.load(SeqCst)
    }
    pub(crate) fn views(&self, excluded: &[usize]) -> Vec<View> {
        self.bs
            .iter()
            .enumerate()
            .map(|(i, b)| View {
                idx: i,
                weight: b.weight,
                active: b.active.load(SeqCst),
                ok: b.healthy.load(SeqCst)
                    && self.now() >= b.ejected_until.load(SeqCst)
                    && !excluded.contains(&i),
            })
            .collect()
    }
    pub(crate) fn record(&self, i: usize, ok: bool) {
        let b = &self.bs[i];
        if ok {
            b.fails.store(0, SeqCst);
        } else if b.fails.fetch_add(1, SeqCst) + 1 >= 3 {
            // passive ejection
            b.ejected_until.store(self.now() + self.eject_ms, SeqCst);
            b.fails.store(0, SeqCst);
        }
    }
    /// Active health check round (a real proxy runs this on a timer). 2 failures => down, 2 successes => up.
    pub(crate) async fn health_round(&self) {
        for b in &self.bs {
            let ok = self
                .c
                .get(format!("{}/healthz", b.base))
                .timeout(Duration::from_millis(300))
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false);
            if ok {
                b.bad_streak.store(0, SeqCst);
                if b.ok_streak.fetch_add(1, SeqCst) + 1 >= 2 {
                    b.healthy.store(true, SeqCst);
                }
            } else {
                b.ok_streak.store(0, SeqCst);
                if b.bad_streak.fetch_add(1, SeqCst) + 1 >= 2 {
                    b.healthy.store(false, SeqCst);
                }
            }
        }
    }
}

pub(crate) fn plain(status: u16, msg: &str, extra: &[(&str, String)]) -> Response {
    let mut b = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in extra {
        b = b.header(*k, v);
    }
    b.body(Body::from(json!({"error": msg}).to_string()))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_named_by_connection_are_hop_by_hop_too() {
        let mut h = HeaderMap::new();
        h.insert("connection", "close, X-Trace".parse().unwrap());
        h.insert("x-trace", "1".parse().unwrap());
        h.insert("te", "trailers".parse().unwrap());
        h.insert("x-keep", "1".parse().unwrap());
        let out = strip_hop(&h);
        assert_eq!(out.len(), 1);
        assert!(out.contains_key("x-keep"));
    }

    #[test]
    fn a_request_id_is_short_and_from_a_safe_alphabet() {
        assert!(valid_rid("trace-abc.123_x"));
        for bad in ["", "has space", "line\nbreak", "quote\"", &"x".repeat(65)] {
            assert!(!valid_rid(bad), "{bad:?}");
        }
        assert!(valid_rid(&"x".repeat(64)));
    }

    #[test]
    fn only_get_head_put_delete_and_options_are_retried() {
        for m in ["GET", "HEAD", "PUT", "DELETE", "OPTIONS"] {
            assert!(is_idempotent(m));
        }
        for m in ["POST", "PATCH", "CONNECT"] {
            assert!(!is_idempotent(m));
        }
    }
}
