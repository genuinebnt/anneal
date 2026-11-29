//! The lab itself: every limiter on the same seeded traffic, the claims each table must bear out, the noisy
//! neighbour, idle eviction, and the concurrency limiter under real threads. Each check returns the lines it reports.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::checks::traffic::{pattern_table, replay, run_global, tally, traffic};
use crate::{
    ConcurrencyLimiter, Gcra, INTERVAL_MS, KeyedLimiter, LIMIT, Limiter, Permit, TokenBucket,
};

/// The three tables (steady overload, bursts, bursts on window edges), and what they must show: the fixed window
/// lets 2x through at an edge, the sliding log never lets more than the limit into any window, and the sliding
/// counter stays below the fixed window's worst case.
pub fn check_patterns() -> Vec<String> {
    let t = traffic();
    let (mut lines, steady_r) = pattern_table("steady 2x overload", &t.steady);
    let (more, bursty_r) = pattern_table("bursty (30-request spikes)", &t.bursty);
    lines.extend(more);
    let (more, boundary_r) = pattern_table("boundary-burst straddling window edges", &t.boundary);
    lines.extend(more);

    // 1. Fixed window: LIMIT just before the edge + LIMIT just after = 2x LIMIT in ~20 ms.
    assert_eq!(boundary_r["fixed-window"].max_window, 2 * LIMIT as usize);
    // 2. Sliding log is exact: never more than LIMIT in ANY sliding window, on every pattern.
    for r in [&steady_r, &bursty_r, &boundary_r] {
        assert!(r["sliding-log"].max_window <= LIMIT as usize);
    }
    assert_eq!(boundary_r["sliding-log"].max_window, LIMIT as usize);
    // The sliding counter is only an estimate, but it should stay far below the fixed window's 2x worst case.
    assert!(boundary_r["sliding-counter"].max_window < 2 * LIMIT as usize);
    lines
}

/// Claim 3, the token bucket: a burst up to capacity, then exactly the steady rate.
pub fn check_token_bucket() -> Vec<String> {
    let mut tb = TokenBucket::new(LIMIT, INTERVAL_MS);
    let burst = (0..25).filter(|_| tb.check(0)).count();
    let steady_phase = (1..=40).filter(|k| tb.check(k * 50)).count(); // offered 20/s for 2 s
    let lines = vec![
        String::new(),
        format!(
            "token bucket: burst of 25 admitted {burst}; then 40 offers at 20/s admitted {steady_phase} (10/s)"
        ),
    ];
    assert_eq!(burst, LIMIT as usize);
    assert_eq!(steady_phase, 20);
    lines
}

/// Claim 4: GCRA == token bucket (and the leaky meter). GCRA's TAT is the time at which the bucket would be
/// empty-to-full again, so credit = cap - max(0, TAT - now). Allow-test and update are algebraically the same, and
/// with integer ms there is no float rounding to make them diverge.
pub fn check_gcra_matches_token_bucket() {
    let t = traffic();
    for (name, traffic) in [
        ("steady", &t.steady),
        ("bursty", &t.bursty),
        ("boundary", &t.boundary),
    ] {
        let (_, r) = pattern_table(name, traffic);
        assert_eq!(
            r["gcra"].decisions, r["token-bucket"].decisions,
            "{name}: gcra vs token bucket"
        );
        assert_eq!(
            r["leaky-meter"].decisions, r["token-bucket"].decisions,
            "{name}: leaky vs token bucket"
        );
        assert_eq!(r["gcra"].decisions.len(), traffic.len());
    }
}

/// Claim 5, the noisy neighbour: shared limiter starves quiet tenants; per-key limiting protects them.
pub fn check_tenants() -> Vec<String> {
    let tenant_t = traffic().tenants;
    let mut shared = TokenBucket::new(LIMIT, INTERVAL_MS);
    let shared_s = run_global(&mut shared, &tenant_t);
    let mut keyed = KeyedLimiter::new(|| TokenBucket::new(LIMIT, INTERVAL_MS), 2000);
    let keyed_s = replay(&tenant_t, |r| keyed.check(r.key, r.t));
    let mut lines = vec![
        String::new(),
        "== many tenants: noisy tenant 0 (200 req/s) + 10 quiet tenants (~4 req/s each) =="
            .to_string(),
        format!(
            "{:<14}{:>16}{:>16}",
            "strategy", "quiet allowed", "noisy allowed"
        ),
    ];
    for (label, s) in [("one shared", &shared_s), ("per-key", &keyed_s)] {
        let (qa, qn) = tally(&tenant_t, &s.decisions, |k| k != 0);
        let (na, nn) = tally(&tenant_t, &s.decisions, |k| k == 0);
        lines.push(format!("{label:<14}{:>12}/{qn:<3}{:>12}/{nn}", qa, na));
    }
    let (shared_qa, quiet_n) = tally(&tenant_t, &shared_s.decisions, |k| k != 0);
    let (keyed_qa, _) = tally(&tenant_t, &keyed_s.decisions, |k| k != 0);
    let (noisy_a, _) = tally(&tenant_t, &keyed_s.decisions, |k| k == 0);
    assert!(
        shared_qa * 2 < quiet_n,
        "a shared bucket starves quiet tenants"
    );
    assert_eq!(
        keyed_qa, quiet_n,
        "per-key limiting never rejects a polite tenant"
    );
    assert!(
        noisy_a <= LIMIT as usize * 11,
        "the noisy tenant is held to its own quota (~10/s + burst)"
    );
    assert!(keyed.len() <= 11);
    lines
}

/// Idle eviction: 1000 one-shot keys vanish once they have been quiet longer than `idle_ms`.
pub fn check_idle_eviction() -> Vec<String> {
    let mut churn = KeyedLimiter::new(|| Gcra::new(LIMIT, INTERVAL_MS), 2000);
    for k in 0..1000 {
        assert!(churn.check(k, k as u64));
    }
    let before = churn.len();
    churn.check(9999, 10_000);
    let lines = vec![
        String::new(),
        format!(
            "key eviction: {before} keys tracked, {} after 2 s idle sweep",
            churn.len()
        ),
    ];
    assert_eq!((before, churn.len()), (1000, 1));
    lines
}

/// The concurrency limiter: 8 threads never hold more than 4 permits at once and every permit is released; then an
/// AIMD limit that follows a backend whose capacity drops from 40 to 10.
pub fn check_concurrency() -> Vec<String> {
    // Real threads: the invariant must hold under any interleaving, so the assertion is deterministic even though timing is not.
    let cl = ConcurrencyLimiter::new(4, 1, 4);
    let (observed, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let (cl, observed, peak) = (cl.clone(), Arc::clone(&observed), Arc::clone(&peak));
            thread::spawn(move || {
                let mut granted = 0usize;
                for _ in 0..5000 {
                    if let Some(_permit) = cl.try_acquire() {
                        granted += 1;
                        // `observed` is incremented after and decremented before the permit, so it never over-counts.
                        peak.fetch_max(
                            observed.fetch_add(1, Ordering::AcqRel) + 1,
                            Ordering::AcqRel,
                        );
                        thread::yield_now();
                        observed.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                granted
            })
        })
        .collect();
    let granted: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
    let mut lines = vec![
        String::new(),
        "== concurrency limiter: 8 threads x 5000 tries, max 4 in flight ==".to_string(),
        format!(
            "granted {granted}, peak observed in flight {}, leaked permits {}",
            peak.load(Ordering::Acquire),
            cl.in_flight()
        ),
    ];
    assert!(
        granted > 0 && peak.load(Ordering::Acquire) <= 4,
        "never more than max in flight"
    );
    assert_eq!(cl.in_flight(), 0, "Drop released every permit");

    // Deterministic AIMD: the backend can really serve `capacity` at once; load always exceeds it.
    let aimd = ConcurrencyLimiter::new(2, 1, 100);
    let mut limits = Vec::new();
    for round in 0..300 {
        let capacity = if round < 150 { 40 } else { 10 }; // the backend degrades halfway through
        let held: Vec<Permit> = std::iter::from_fn(|| aimd.try_acquire())
            .take(200)
            .collect();
        if held.len() > capacity {
            aimd.on_overload()
        } else {
            aimd.on_success()
        }
        limits.push(aimd.limit());
    }
    let (before, after) = (
        limits[100..150].iter().max().unwrap(),
        limits[200..].iter().max().unwrap(),
    );
    lines.push(format!(
        "AIMD limit: peaked at {before} while backend capacity was 40, then {after} after it dropped to 10"
    ));
    assert!(
        *before > 20 && *before <= 41,
        "AIMD probes up to just above capacity"
    );
    assert!(
        *after <= 11 && limits.iter().all(|&l| l >= 1),
        "AIMD backs off after the backend degrades"
    );
    lines
}
