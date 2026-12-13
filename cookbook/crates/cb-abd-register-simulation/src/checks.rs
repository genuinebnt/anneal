//! The checks the binary runs, in the order of the old `main`. `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each prints what it found, as the single file did, and panics when a promise fails.

use std::collections::HashSet;

use crate::shrink::shrink;
use crate::{Bugs, Config, Tape, fails, lin, run, run_seed, verdict};

/// A tape that picks the worst loss and copy rates, then runs out, injects neither: every draw after its end is 0.
pub fn zero_means_no_fault() {
    let correct = Config::default();

    let r = run(&correct, Tape::replay(vec![4, 3], 0));
    assert_eq!((r.drops, r.dups), (0, 0), "0 must mean no fault");
}

/// One seed gives one run, for 200 seeds.
pub fn one_seed_one_run() {
    let correct = Config::default();

    for seed in 0..200 {
        let (a, b) = (run_seed(&correct, seed), run_seed(&correct, seed));
        assert_eq!(
            (a.trace_hash, &a.tape, a.events),
            (b.trace_hash, &b.tape, b.events),
            "seed {seed}"
        );
    }
}

/// Unless a `HashMap` decides the order of the resends. Seed 3 resends; Rust randomizes each map's iteration order.
pub fn hash_order_breaks_replay() {
    let correct = Config::default();

    let traces = |cfg: &Config| {
        (0..40)
            .map(|_| run_seed(cfg, 3).trace_hash)
            .collect::<HashSet<_>>()
            .len()
    };
    let hazard = Config {
        hazard_hash_order: true,
        ..Config::default()
    };
    let (ordered, hashed) = (traces(&correct), traces(&hazard));
    assert!(ordered == 1 && hashed > 1, "{ordered} {hashed}");
    println!(
        "40 runs of seed 3: {ordered} trace with ordered resends, {hashed} with HashMap order"
    );
}

/// The correct register over 6000 seeds: every verdict is a real "yes", and the faults really happen.
pub fn correct_register_is_linearizable() {
    let correct = Config::default();

    let (mut ops, mut pending, mut events, mut lost, mut late) = (0, 0, 0, 0, 0);
    let mut micros = 0; // virtual time
    for seed in 0..6000 {
        let r = run_seed(&correct, seed);
        assert_eq!(verdict(&r), lin::Verdict::Linearizable, "seed {seed}");
        ops += r.history.len();
        pending += r.history.iter().filter(|o| o.output.is_none()).count();
        events += r.events;
        micros += r.virtual_time;
        lost += r.lost_writes;
        late += r.lost_after_restart;
    }
    assert!(pending > 0 && lost > 100 && late > 10);
    println!(
        "correct, 6000 seeds: {ops} operations ({pending} never returned), {events} events, {lost} disk writes lost to crashes ({late} after a restart)"
    );
    println!("  simulated time: {} seconds", micros / 1_000_000);
}

/// Regression: each of these seeds made a writer reuse a timestamp before `last_counter`.
pub fn regression_seeds_stay_linearizable() {
    let correct = Config::default();

    for seed in [585_801, 1_312_797, 1_695_322, 1_923_836] {
        assert_eq!(
            verdict(&run_seed(&correct, seed)),
            lin::Verdict::Linearizable,
            "regression seed {seed}"
        );
    }
}

/// Each planted bug is found within 2000 seeds, replays, and shrinks to at most six operations.
pub fn planted_bugs_are_found_and_shrunk() {
    let correct = Config::default();

    println!(
        "{:<20}{:>11}{:>14}{:>14}",
        "bug", "first seed", "failing/2000", "operations"
    );
    for (i, name) in Bugs::NAMES.iter().enumerate() {
        let cfg = Config {
            bugs: Bugs::only(i),
            ..Config::default()
        };
        let failing: Vec<u64> = (0..2000).filter(|&s| fails(&run_seed(&cfg, s))).collect();
        let seed = *failing
            .first()
            .unwrap_or_else(|| panic!("{name} was never found"));
        let first = run_seed(&cfg, seed);
        assert_eq!(first.trace_hash, run_seed(&cfg, seed).trace_hash);
        assert!(!fails(&run_seed(&correct, seed)));
        let (small, _) = shrink(&cfg, seed, &first, 300_000);
        assert!(fails(&small) && small.history.len() <= 6, "{name}");
        println!(
            "{name:<20}{seed:>11}{:>14}{:>9} -> {}",
            failing.len(),
            first.history.len(),
            small.history.len()
        );
        if i == 0 {
            println!("  smallest failing history for {name}, seed {seed}:");
            for o in &small.history {
                let ret = if o.ret == u64::MAX {
                    "never".into()
                } else {
                    o.ret.to_string()
                };
                println!(
                    "    client {} {:?} -> {:?} [{}, {ret}]",
                    o.client, o.input, o.output, o.call
                );
            }
        }
    }
}
