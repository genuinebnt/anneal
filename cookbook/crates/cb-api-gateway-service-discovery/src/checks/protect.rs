//! The protection checks: the breaker's exact transitions and stale results, the retry budget's bound after every
//! event, and what hedging after p95 does to p99.

use crate::Rng;
use crate::protect::{Breaker, Permit, RetryBudget, State, hedged, latency, percentile};

pub fn breaker_exact() {
    let mut b = Breaker::new();
    // 9 failures: below the minimum volume
    for _ in 0..9 {
        let p = b.acquire(0).unwrap();
        b.record(p, false, 0);
    }
    assert_eq!(b.state, State::Closed);
    let straggler = b.acquire(0).unwrap(); // admitted while closed, finishes much later
    let p = b.acquire(0).unwrap();
    b.record(p, false, 0);
    assert_eq!(
        b.state,
        State::Open { until: 500 },
        "the 10th failure opens"
    );
    assert!(b.acquire(499).is_none());
    let probes: Vec<Permit> = (0..3).map(|_| b.acquire(500).unwrap()).collect();
    assert!(b.acquire(500).is_none(), "only 3 probes in half-open");
    b.record(straggler, true, 501);
    assert_eq!(
        b.state,
        State::HalfOpen {
            admitted: 3,
            succeeded: 0
        },
        "a result from the closed epoch is ignored"
    );
    b.record(probes[0], true, 502);
    b.record(probes[1], false, 503);
    assert_eq!(
        b.state,
        State::Open { until: 1003 },
        "one failed probe re-opens"
    );
    b.record(probes[2], true, 504); // stale again
    let probes: Vec<Permit> = (0..3).map(|_| b.acquire(1003).unwrap()).collect();
    probes.into_iter().for_each(|p| b.record(p, true, 1004));
    assert_eq!(b.state, State::Closed);
    assert_eq!(
        (
            b.metrics.opened,
            b.metrics.half_opened,
            b.metrics.closed,
            b.metrics.stale_ignored
        ),
        (2, 2, 1, 2)
    );
    // ratio threshold: exactly 50% of a full window opens, 9 failures in 20 never does
    for (failures_per_20, should_open) in [(9, false), (10, true)] {
        let mut b = Breaker::new();
        // successes first, so no short prefix of the stream reaches the ratio early
        for i in 0..20 {
            if let Some(p) = b.acquire(0) {
                b.record(p, i < 20 - failures_per_20, 0);
            }
        }
        assert_eq!(
            matches!(b.state, State::Open { .. }),
            should_open,
            "{failures_per_20}/20"
        );
    }
    println!(
        "  breaker: opens at volume 10 and ratio 50%, ignores stale results, needs 3 good probes to close"
    );
}

pub fn retry_budget_test() {
    let mut r = Rng(5);
    for _ in 0..500 {
        let (percent, burst) = (r.below(30), 1 + r.below(10));
        let mut b = RetryBudget::new(percent, burst);
        let (mut requests, mut retries) = (0u64, 0u64);
        for _ in 0..1000 {
            if r.below(3) == 0 {
                b.on_request();
                requests += 1;
            } else {
                retries += u64::from(b.try_retry());
            }
            assert!(
                retries * 100 <= requests * percent + burst * 100,
                "{retries} retries for {requests} requests at {percent}% + {burst}"
            );
        }
    }
    println!("  500 random streams: retries <= ratio x requests + burst after EVERY event");
}

pub fn hedging_test() {
    let n = 100_000;
    let mut r = Rng(6);
    let mut plain: Vec<u64> = (0..n).map(|_| latency(&mut r)).collect();
    plain.sort_unstable();
    let delay = percentile(&plain, 0.95);
    let mut copies = 0;
    let mut with: Vec<u64> = (0..n)
        .map(|_| {
            let (l, c) = hedged(delay, &mut r);
            copies += c;
            l
        })
        .collect();
    with.sort_unstable();
    let (p99, p99_hedged) = (percentile(&plain, 0.99), percentile(&with, 0.99));
    let extra = f64::from(copies) / f64::from(n) - 1.0;
    assert!(
        extra < 0.06,
        "hedging after p95 adds about 5% load, got {extra:.3}"
    );
    assert!(p99 > 200 && p99_hedged < 50, "p99 {p99} -> {p99_hedged}");
    println!(
        "  hedge after p95 = {delay} ms: p99 {p99} -> {p99_hedged} ms for {:.1}% more requests (independent slowness assumed)",
        extra * 100.0
    );
}
