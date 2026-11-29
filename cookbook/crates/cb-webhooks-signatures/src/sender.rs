//! The sender. It signs every attempt with a fresh timestamp, retries 408, 425, 429, 5xx and transport errors with
//! exponential backoff and "equal jitter", and moves anything else, or an event out of attempts, to a dead-letter list
//! that can be re-driven. Time is a virtual clock: a retry advances it instead of sleeping.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;

use reqwest::Client;

use crate::signature::sign_header;
pub(crate) struct Dead {
    pub(crate) event_id: String,
    pub(crate) attempts: u32,
    pub(crate) reason: String,
    pub(crate) payload: String,
}
pub(crate) struct Sender {
    c: Client,
    url: String,
    secrets: Vec<String>, // sign with ALL of them while rotating (receiver accepts any match)
    clock: Arc<AtomicU64>, // injectable (virtual) clock
    max_attempts: u32,
    base: u64,
    pub(crate) cap: u64,
    rng: u64,
    pub(crate) delays: Vec<u64>,
    pub(crate) dlq: Vec<Dead>,
}
fn retryable(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500..=599)
}

impl Sender {
    pub(crate) fn new(c: &Client, url: String, secrets: &[&str], clock: Arc<AtomicU64>) -> Sender {
        Sender {
            c: c.clone(),
            url,
            secrets: secrets.iter().map(|s| s.to_string()).collect(),
            clock,
            max_attempts: 5,
            base: 30,
            cap: 3600,
            rng: 0x9E3779B97F4A7C15,
            delays: vec![],
            dlq: vec![],
        }
    }
    fn next_rand(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }
    /// Exponential backoff with "equal jitter": delay in [ceiling/2, ceiling].
    pub(crate) fn backoff(&mut self, failed_attempt: u32) -> u64 {
        // a plain shift would lose high bits (or panic) after many attempts
        let doubled = 1u64
            .checked_shl(failed_attempt.saturating_sub(1))
            .and_then(|factor| self.base.checked_mul(factor));
        let ceil = doubled.unwrap_or(self.cap).min(self.cap);
        ceil / 2 + self.next_rand() % (ceil / 2 + 1)
    }
    async fn post_once(&self, payload: &str) -> Result<u16, String> {
        let secrets: Vec<&str> = self.secrets.iter().map(String::as_str).collect();
        let sig = sign_header(&secrets, self.clock.load(SeqCst), payload.as_bytes()); // fresh timestamp per attempt
        let r = self
            .c
            .post(&self.url)
            .header("webhook-signature", sig)
            .header("content-type", "application/json")
            .body(payload.to_string())
            .send()
            .await;
        r.map(|r| r.status().as_u16()).map_err(|e| e.to_string())
    }
    /// Returns the number of attempts used; failed events land in the DLQ.
    pub(crate) async fn deliver(&mut self, event_id: &str, payload: &str) -> u32 {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let res = self.post_once(payload).await;
            match &res {
                Ok(s) if (200..300).contains(s) => {
                    println!("   [sender] {event_id} attempt {attempt}: {s} delivered");
                    return attempt;
                }
                Ok(s) if !retryable(*s) => {
                    println!(
                        "   [sender] {event_id} attempt {attempt}: {s} permanent failure -> dead letter"
                    );
                    self.dlq.push(Dead {
                        event_id: event_id.into(),
                        attempts: attempt,
                        reason: format!("HTTP {s}"),
                        payload: payload.into(),
                    });
                    return attempt;
                }
                other => {
                    if attempt >= self.max_attempts {
                        println!(
                            "   [sender] {event_id} attempt {attempt}: {other:?} out of attempts -> dead letter"
                        );
                        self.dlq.push(Dead {
                            event_id: event_id.into(),
                            attempts: attempt,
                            reason: format!("{other:?}"),
                            payload: payload.into(),
                        });
                        return attempt;
                    }
                    let d = self.backoff(attempt);
                    println!(
                        "   [sender] {event_id} attempt {attempt}: {other:?} -> retry in {d}s (virtual)"
                    );
                    self.delays.push(d);
                    self.clock.fetch_add(d, SeqCst); // the injectable sleeper: advance virtual time, do not sleep
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_temporary_failures_are_retried() {
        for status in [408, 425, 429, 500, 502, 503, 599] {
            assert!(retryable(status), "{status}");
        }
        for status in [200, 307, 400, 401, 404, 409, 413] {
            assert!(!retryable(status), "{status}");
        }
    }

    #[test]
    fn backoff_doubles_up_to_the_cap_and_stays_in_the_upper_half() {
        let mut s = Sender::new(
            &Client::new(),
            String::new(),
            &[],
            Arc::new(AtomicU64::new(0)),
        );
        for attempt in 1..=12 {
            let ceiling = (30u64 << (attempt - 1)).min(3600);
            let d = s.backoff(attempt);
            assert!(
                (ceiling / 2..=ceiling).contains(&d),
                "attempt {attempt}: {d}"
            );
        }
        assert!(s.backoff(u32::MAX) <= 3600, "no overflow, no panic");
    }
}
