//! The edge cases: a clock that goes back, a burst of 0, idle eviction that must not hand quota back, the
//! per-key state sizes, and a limit that drops while an admission is in progress.

use std::collections::{HashMap, VecDeque};
use std::mem::size_of;

use crate::checks::traffic::XorShift;
use crate::{
    ConcurrencyLimiter, FixedWindow, Gcra, INTERVAL_MS, KeyedLimiter, LIMIT, LeakyMeter, Limiter,
    SlidingCounter, SlidingLog, TokenBucket, WINDOW_MS, lineup,
};

// ---- self-checks for the edges: a clock that goes back, burst 0, eviction, a limit change during admission ----

/// A clock that jumps back never restores quota: five limiters decide as if the clock had stayed at its latest time,
/// and GCRA never admits more than the burst plus what the furthest time has earned.
pub fn check_clock_rollback() {
    for mut l in lineup() {
        let name = l.name();
        let mut offer = |t| (0..20).filter(|_| l.check(t)).count();
        let seen = (offer(10_000), offer(500), offer(10_000));
        assert_eq!(
            seen,
            (LIMIT as usize, 0, 0),
            "{name}: rollback restored quota"
        );
    }
    // Stronger, for all but GCRA: a trace whose clock jumps back gets the same decisions as the same trace on a clock that
    // only moves forward (each time replaced by the latest so far).
    let mut rng = XorShift(0xC10C_C10C);
    for trace in 0..300 {
        let mut base = 5_000u64;
        let times: Vec<u64> = (0..300)
            .map(|_| {
                base += rng.below(60);
                if rng.below(8) == 0 {
                    base.saturating_sub(rng.below(4_000))
                } else {
                    base
                }
            })
            .collect();
        for (mut jumpy, mut steady) in lineup().into_iter().zip(lineup()) {
            let mut latest = 0;
            for &t in &times {
                latest = latest.max(t);
                let (got, clamped) = (jumpy.check(t), steady.check(latest));
                // GCRA may be stricter and then the two drift apart: only the quota bound below applies to it
                if jumpy.name() != "gcra" {
                    assert_eq!(
                        got,
                        clamped,
                        "{} trace {trace} at {t} (latest {latest})",
                        jumpy.name()
                    );
                }
            }
        }
        // GCRA: never more than the burst plus what the furthest time reached has earned
        let mut g = Gcra::new(LIMIT, INTERVAL_MS);
        let admitted = times.iter().filter(|&&t| g.check(t)).count() as u64;
        let span = times.iter().max().unwrap() - times[0];
        assert!(
            admitted <= LIMIT as u64 + span / INTERVAL_MS,
            "gcra trace {trace}"
        );
    }
    let mut keyed = KeyedLimiter::new(|| TokenBucket::new(LIMIT, INTERVAL_MS), 2000);
    let mut offer = |key, t| (0..20).filter(|_| keyed.check(key, t)).count();
    assert_eq!(offer(1, 10_000), LIMIT as usize);
    assert_eq!((offer(1, 500), offer(2, 500)), (0, LIMIT as usize));
    assert_eq!((offer(1, 10_000), offer(2, 10_000)), (0, 0));
}

/// A burst of 0 admits nothing, at any time, in every algorithm.
pub fn check_burst_zero() {
    let mut none: [Box<dyn Limiter>; 6] = [
        Box::new(FixedWindow::new(0, WINDOW_MS)),
        Box::new(SlidingLog::new(0, WINDOW_MS)),
        Box::new(SlidingCounter::new(0, WINDOW_MS)),
        Box::new(TokenBucket::new(0, INTERVAL_MS)),
        Box::new(LeakyMeter::new(0, INTERVAL_MS)),
        Box::new(Gcra::new(0, INTERVAL_MS)),
    ];
    for l in &mut none {
        assert!(
            [0, 1, 5_000, 2].iter().all(|&t| !l.check(t)),
            "{}",
            l.name()
        );
    }
}

/// With an eviction time of 1 ms, a keyed limiter must still decide exactly like one that never forgets a key.
pub fn check_eviction<L: Limiter>(make: fn() -> L) {
    let mut rng = XorShift(0xE51C_7ED5);
    let mut keyed = KeyedLimiter::new(make, 1);
    let mut kept: HashMap<u32, L> = HashMap::new();
    let (mut t, mut evicted) = (0u64, false);
    for step in 0..20_000 {
        // mostly a burst at one instant, sometimes a gap on either side of each recovery time
        if rng.below(12) == 0 {
            t += [1, 99, 999, 1000, 1001, 1999, 2000, 2500][rng.below(8) as usize];
        }
        let key = rng.below(3) as u32;
        let want = kept.entry(key).or_insert_with(make).check(t);
        let got = keyed.check(key, t);
        assert_eq!(got, want, "{} step {step} key {key} at {t}", make().name());
        evicted |= keyed.len() < kept.len();
    }
    assert!(evicted, "the check must actually evict");
}

/// The per-key state of each algorithm has the size the table prints.
pub fn check_state_bytes() {
    let bytes: HashMap<_, _> = lineup()
        .iter()
        .map(|l| (l.name(), l.state_bytes()))
        .collect();
    assert_eq!(bytes["fixed-window"], 12); // time + count
    assert_eq!(bytes["sliding-counter"], 16); // time + two counts
    assert_eq!(bytes["token-bucket"], 16); // credit + time
    assert_eq!(bytes["leaky-meter"], 16); // level + time
    assert_eq!(bytes["gcra"], 8); // one time
    assert!(bytes["sliding-log"] >= size_of::<VecDeque<u64>>() + LIMIT as usize * 8);
}

/// The limit drops from 4 to 2 after an admission has read the state and before it takes the slot.
pub fn check_limit_change_during_acquire() {
    let cl = ConcurrencyLimiter::new(4, 1, 4);
    let held = [cl.try_acquire().unwrap(), cl.try_acquire().unwrap()];
    let mut lowered = false;
    let late = cl.try_acquire_observed(|| {
        if !std::mem::replace(&mut lowered, true) {
            cl.on_overload();
        }
    });
    assert!(
        late.is_none(),
        "admitted against a limit that was already lowered"
    );
    assert_eq!((cl.limit(), cl.in_flight()), (2, held.len()));
    drop(held);
    assert_eq!((cl.limit(), cl.in_flight()), (2, 0));
}
