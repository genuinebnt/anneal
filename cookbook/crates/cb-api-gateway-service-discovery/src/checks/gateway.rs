//! The gateway check: four fault scenarios on the simulation, and the SLO-style invariants they must keep.

use crate::gateway::{BULKHEAD, Faults, all_bad, one_bad, simulate};
use crate::protect::State;

pub fn gateway_test() {
    println!(
        "  {:<34}{:>9}{:>9}{:>10}{:>9}{:>12}",
        "scenario", "requests", "success", "attempts", "retries", "to sick #2"
    );
    let run = |name: &str, f: Faults| {
        let rep = simulate(&f, 7);
        println!(
            "  {name:<34}{:>9}{:>8.2}%{:>10}{:>9}{:>12}",
            rep.requests,
            rep.ok as f64 * 100.0 / rep.requests as f64,
            rep.attempts,
            rep.retries,
            rep.per_instance_bad_window[2]
        );
        rep
    };
    let protected = run(
        "one sick instance, breaker",
        Faults {
            failing: one_bad,
            use_breaker: true,
            budget_percent: 10,
        },
    );
    let naked = run(
        "one sick instance, no breaker",
        Faults {
            failing: one_bad,
            use_breaker: false,
            budget_percent: 10,
        },
    );
    let outage = run(
        "full outage, 10% budget",
        Faults {
            failing: all_bad,
            use_breaker: false,
            budget_percent: 10,
        },
    );
    let storm = run(
        "full outage, 200% budget",
        Faults {
            failing: all_bad,
            use_breaker: false,
            budget_percent: 200,
        },
    );

    // SLO-style invariants
    assert!(
        protected.ok * 1000 >= protected.requests * 995,
        "99.5% success with one of five instances sick"
    );
    for (i, &(opened, closed, state)) in protected.breakers.iter().enumerate() {
        if i == 2 {
            assert!(
                opened >= 1 && closed >= 1 && state == State::Closed,
                "the sick breaker opened and later recovered: {opened} {closed} {state:?}"
            );
        } else {
            assert_eq!(opened, 0, "healthy instance {i} must never trip");
        }
    }
    assert!(
        protected.per_instance_bad_window[2] * 4 < naked.per_instance_bad_window[2],
        "the breaker shields the sick instance"
    );
    assert!(protected.ok > naked.ok);
    assert_eq!(
        protected.ok_after_recovery, protected.requests_after_recovery,
        "after recovery every request succeeds"
    );
    assert!(
        outage.budget_denied > 0 && outage.attempts * 100 <= outage.requests * 110 + 2000,
        "load stays within 1.1x + burst during an outage"
    );
    assert!(
        storm.attempts > outage.attempts + outage.requests / 10,
        "a loose budget multiplies load on a dead service"
    );
    assert!(protected.max_in_flight <= BULKHEAD && naked.max_in_flight <= BULKHEAD);
}
