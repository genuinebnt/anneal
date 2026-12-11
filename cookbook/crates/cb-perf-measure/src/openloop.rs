//! Closed-loop and open-loop load against one server, and why only the second tells you what users feel.
//!
//! The "server" is a single thread that handles one request at a time (a closure). The generator wants to send a
//! request every `interval`.
//!
//! - **Closed loop:** send, wait for the reply, record the time, send the next. If the server stalls for 40 ms, the
//!   generator stalls with it. The requests that should have been sent during the stall never exist, so the report
//!   shows one slow request instead of forty.
//! - **Open loop:** requests are *due* at fixed times. A request's latency runs from its due time to its completion,
//!   so a request that had to wait behind a stalled one is charged for the wait.

use std::hint::black_box;
use std::time::{Duration, Instant};

use crate::histogram::Histogram;

/// Busy-waits for `d`. A sleep would hand the core back to the scheduler and add its own jitter to the service time.
pub fn spin_for(d: Duration) {
    let end = Instant::now() + d;
    while Instant::now() < end {
        black_box(());
    }
}

fn wait_until(t: Instant) {
    // Sleep most of the gap, then spin: `sleep` can overshoot by a scheduler tick (often 50 µs to 1 ms).
    loop {
        let now = Instant::now();
        if now >= t {
            return;
        }
        let gap = t - now;
        if gap > Duration::from_micros(1500) {
            std::thread::sleep(gap - Duration::from_millis(1));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// Closed loop: `n` requests, latency = service time only. Request `i` is passed to the server so a test can inject a
/// stall at a chosen request.
pub fn closed_loop(n: usize, interval: Duration, mut server: impl FnMut(usize)) -> Histogram {
    let mut h = Histogram::new();
    let start = Instant::now();
    for i in 0..n {
        wait_until(start + interval * i as u32); // pace the sends, but never run ahead of the server
        let t = Instant::now();
        server(i);
        h.record(t.elapsed().as_nanos() as u64);
    }
    h
}

/// Open loop: request `i` is due at `start + i * interval`. If the server is behind, the next request starts at once
/// (a real arrival queue would hold it), and its latency still counts from its due time.
pub fn open_loop(n: usize, interval: Duration, mut server: impl FnMut(usize)) -> Histogram {
    let mut h = Histogram::new();
    let start = Instant::now();
    for i in 0..n {
        let due = start + interval * i as u32;
        wait_until(due);
        server(i);
        h.record(due.elapsed().as_nanos() as u64);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_millis(1);
    const N: usize = 400;
    const STALL_AT: usize = 100;

    fn server(i: usize) {
        spin_for(Duration::from_micros(100));
        if i == STALL_AT {
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    /// The headline result. One 60 ms stall in 400 requests (0.25% of them):
    ///  - the closed loop sees one slow request, so its p99 is the normal ~0.1 ms;
    ///  - the open loop charges the 60 requests that were due during the stall: about 15% of the run, so p99 is tens of ms.
    #[test]
    fn closed_loop_hides_the_stall_and_open_loop_shows_it() {
        let closed = closed_loop(N, INTERVAL, server);
        let open = open_loop(N, INTERVAL, server);
        let ms = |ns: u64| ns as f64 / 1e6;
        assert!(closed.max() >= 59_000_000, "the stall itself must be recorded once: {}", ms(closed.max()));
        assert!(ms(closed.quantile(0.99)) < 5.0, "closed p99 {} ms", ms(closed.quantile(0.99)));
        assert!(ms(open.quantile(0.99)) > 20.0, "open p99 {} ms", ms(open.quantile(0.99)));
        assert!(ms(open.quantile(0.90)) > 10.0, "open p90 {} ms", ms(open.quantile(0.90)));
    }

    /// Correcting the closed-loop result after the fact recovers part of the tail. It assumes each missing request
    /// would have waited only for the stall, not for the backlog behind it, so it under-reports the middle of the tail.
    #[test]
    fn back_filling_recovers_the_tail() {
        let raw = closed_loop(N, INTERVAL, server);
        let mut corrected = Histogram::new();
        corrected.merge(&raw);
        // The closed loop kept the stalled request as one sample; add the ones the generator never sent.
        let stall = raw.max();
        let missing = (stall / INTERVAL.as_nanos() as u64).saturating_sub(1);
        let mut filled = Histogram::new();
        filled.record_corrected(stall, INTERVAL.as_nanos() as u64);
        assert_eq!(filled.len(), missing + 1);
        corrected.merge(&filled);
        assert!(corrected.len() > raw.len() + 40);
        assert!(corrected.quantile(0.99) > 20_000_000, "p99 {}", corrected.quantile(0.99));
    }

    #[test]
    fn without_a_stall_the_two_agree() {
        let quiet = |_: usize| spin_for(Duration::from_micros(100));
        let (c, o) = (closed_loop(200, INTERVAL, quiet), open_loop(200, INTERVAL, quiet));
        let ratio = o.quantile(0.5) as f64 / c.quantile(0.5) as f64;
        assert!(ratio < 3.0, "medians differ by {ratio}x with no stall");
    }
}
