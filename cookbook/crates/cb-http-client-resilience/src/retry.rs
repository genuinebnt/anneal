//! What the client does around each call. `Robust::send` retries only what is safe to send twice (an idempotent
//! method, or a request with an `Idempotency-Key`), only on statuses that may pass (5xx, 408, 425, 429) and on
//! transport errors, with full-jitter backoff and `Retry-After` as a floor. The delays are recorded on a virtual
//! clock and slept only a hundredth of. The breaker fails fast while a service is down, on an injectable clock.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Client;

use crate::transcript::{Resp, err_kind, try_call};

pub(crate) struct Robust {
    pub(crate) c: Client,
    max_attempts: u32,
    base_ms: u64,
    cap_ms: u64,
    rng: Mutex<u64>,
    pub(crate) delays: Mutex<Vec<u64>>, // virtual delays chosen before each retry
    pub(crate) failures: Mutex<Vec<String>>, // why each failed attempt failed ("timeout", "HTTP 503", ...)
}
fn idempotent(method: &str, has_key: bool) -> bool {
    matches!(method, "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS") || has_key
}
fn retryable_status(s: u16) -> bool {
    matches!(s, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

impl Robust {
    pub(crate) fn new(per_try: Duration, pooled: bool) -> Robust {
        let mut b = Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_millis(500))
            .timeout(per_try);
        if !pooled {
            b = b.pool_max_idle_per_host(0);
        }
        Robust {
            c: b.build().unwrap(),
            max_attempts: 4,
            base_ms: 100,
            cap_ms: 5_000,
            rng: Mutex::new(0x853C49E6748FEA9B),
            delays: Mutex::new(vec![]),
            failures: Mutex::new(vec![]),
        }
    }
    /// Full jitter: uniform in [0, min(cap, base * 2^(n-1))].
    fn backoff(&self, failed: u32) -> u64 {
        let ceil = self.cap_ms.min(self.base_ms << (failed - 1));
        let mut r = self.rng.lock().unwrap();
        *r ^= *r << 13;
        *r ^= *r >> 7;
        *r ^= *r << 17;
        *r % (ceil + 1)
    }
    /// Returns (result, attempts used).
    pub(crate) async fn send(
        &self,
        method: &str,
        url: &str,
        body: Option<&str>,
        key: Option<&str>,
    ) -> (Result<Resp, String>, u32) {
        let can_retry = idempotent(method, key.is_some());
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut rb = self.c.request(method.parse().unwrap(), url);
            if let Some(k) = key {
                rb = rb.header("idempotency-key", k);
            }
            if let Some(b) = body {
                rb = rb.body(b.to_string());
            }
            let res = try_call(
                &self.c,
                rb,
                &format!("{method} attempt {attempt}/{}", self.max_attempts),
            )
            .await;
            let (why, wait_ms) = match &res {
                Ok(r) if (200..300).contains(&r.status) => {
                    return (res.map_err(|e| e.to_string()), attempt);
                }
                Ok(r) if !retryable_status(r.status) => {
                    return (res.map_err(|e| e.to_string()), attempt);
                }
                Ok(r) => {
                    let ra = r.h("retry-after").parse::<u64>().ok().map(|s| s * 1000);
                    (format!("HTTP {}", r.status), ra)
                }
                Err(e) => (err_kind(e).to_string(), None),
            };
            self.failures.lock().unwrap().push(why.clone());
            if !can_retry {
                println!(
                    "   => {why}: {method} without an idempotency key is NOT retried (the server may have acted on it)"
                );
                return (res.map_err(|e| e.to_string()), attempt);
            }
            if attempt >= self.max_attempts {
                println!("   => {why}: out of attempts");
                return (res.map_err(|e| e.to_string()), attempt);
            }
            let delay = self.backoff(attempt).max(wait_ms.unwrap_or(0)); // Retry-After is a floor
            println!(
                "   => {why}: retry in {delay}ms{}",
                if wait_ms.is_some() {
                    " (honouring Retry-After)"
                } else {
                    ""
                }
            );
            self.delays.lock().unwrap().push(delay);
            tokio::time::sleep(Duration::from_millis(delay / 100)).await; // compressed time: we asserted the virtual delay
        }
    }
}

// ---- circuit breaker with an injectable clock

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum BState {
    Closed(u32),
    Open(u64),
    HalfOpen,
}

pub(crate) struct Breaker {
    st: Mutex<BState>,
    threshold: u32,
    reset_ms: u64,
    clock: Arc<AtomicU64>,
}

impl Breaker {
    /// A closed breaker that opens after `threshold` failures in a row and stays open for `reset_ms` on `clock`.
    pub(crate) fn new(threshold: u32, reset_ms: u64, clock: Arc<AtomicU64>) -> Breaker {
        Breaker {
            st: Mutex::new(BState::Closed(0)),
            threshold,
            reset_ms,
            clock,
        }
    }
    pub(crate) fn allow(&self) -> bool {
        let mut s = self.st.lock().unwrap();
        match *s {
            BState::Closed(_) => true,
            BState::Open(until) if self.clock.load(SeqCst) >= until => {
                *s = BState::HalfOpen;
                true
            } // exactly ONE probe
            BState::Open(_) | BState::HalfOpen => false,
        }
    }
    pub(crate) fn record(&self, ok: bool) {
        let mut s = self.st.lock().unwrap();
        let now = self.clock.load(SeqCst);
        *s = match (*s, ok) {
            (_, true) => BState::Closed(0),
            (BState::Closed(f), false) if f + 1 < self.threshold => BState::Closed(f + 1),
            _ => BState::Open(now + self.reset_ms),
        };
    }
    pub(crate) fn state(&self) -> BState {
        *self.st.lock().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_is_retried_only_with_an_idempotency_key() {
        assert!(!idempotent("POST", false) && idempotent("POST", true));
        assert!(idempotent("PUT", false) && idempotent("DELETE", false));
    }

    #[test]
    fn the_callers_mistakes_are_never_retried() {
        for status in [400, 401, 403, 404, 409, 422] {
            assert!(!retryable_status(status), "{status}");
        }
        assert!(retryable_status(503) && retryable_status(429));
    }

    #[test]
    fn full_jitter_never_passes_the_cap() {
        let r = Robust::new(Duration::from_secs(1), true);
        for failed in 1..=12 {
            let ceiling = r.cap_ms.min(r.base_ms << (failed - 1));
            assert!(r.backoff(failed) <= ceiling, "after {failed} failures");
        }
    }

    #[test]
    fn a_half_open_breaker_lets_one_probe_through() {
        let clock = Arc::new(AtomicU64::new(0));
        let br = Breaker::new(1, 100, clock.clone());
        br.record(false);
        assert_eq!(br.state(), BState::Open(100));
        assert!(!br.allow(), "still open");
        clock.store(100, SeqCst);
        assert!(br.allow(), "the probe");
        assert!(!br.allow(), "a second call while the probe is out");
        br.record(true);
        assert_eq!(br.state(), BState::Closed(0));
    }
}
