//! The checks the binary runs, in the order of the old `main`. `cargo test` runs each one as a test
//! (`tests/checks.rs`). Each prints its findings and panics with a message when a promise fails.

use std::collections::HashSet;

use crate::driver::{describe, hunt, run, shrink};
use crate::plan::gen_plan;
use crate::sim::Sim;
use crate::{PROBE_AT, T_STOP, Variant};

/// Determinism: the same seed and plan replay byte for byte; another seed gives another trace.
pub fn determinism() {
    let plan = gen_plan(77);
    let (a, b) = (
        run(77, Variant::Correct, &plan, true),
        run(77, Variant::Correct, &plan, true),
    );
    assert_eq!(a.trace, b.trace, "same seed must replay byte for byte");
    assert_eq!(a.hash, b.hash);
    assert_ne!(run(78, Variant::Correct, &gen_plan(78), true).hash, a.hash);
    println!(
        "determinism: seed 77 replayed identically ({} trace lines, hash {:016x}); {} ops completed, {} indeterminate, {} entries committed",
        a.trace.len(),
        a.hash,
        a.completed,
        a.indeterminate,
        a.committed_entries
    );
}

/// The correct system survives 2000 seeds of faults: every invariant, linearizability and liveness after healing.
pub fn correct_system_survives() {
    let (mut ops, mut ind, mut buggify, mut committed, mut worst_probe) = (0, 0, 0, 0, 0);
    for seed in 1..=2000 {
        let r = run(seed, Variant::Correct, &gen_plan(seed), false);
        assert!(
            !r.failed(),
            "CORRECT system failed at seed {seed}: {:?} lin_ok={}",
            r.violation,
            r.lin_ok
        );
        assert!(
            r.liveness_ok,
            "seed {seed}: cluster did not recover and converge after healing"
        );
        ops += r.completed;
        ind += r.indeterminate;
        buggify += r.buggify_hits;
        committed += r.committed_entries;
        worst_probe = worst_probe.max(
            r.probe_latency
                .expect("liveness_ok implies the probe completed"),
        );
    }
    println!(
        "correct Raft: 2000 seeds pass all invariants + linearizability + liveness ({ops} client ops completed, {ind} timed out, {committed} log entries committed, {buggify} buggify injections)"
    );
    println!(
        "  slowest post-heal probe: {worst_probe} ticks of the {} available before the simulation stops",
        T_STOP - PROBE_AT
    );
    assert!(ops > 0 && buggify > 0);
}

/// The history the checker reads must order every call and reply: many share a tick, none share an event number.
pub fn history_stamps_are_unique() {
    for seed in 1..=50 {
        let mut sim = Sim::new(seed, Variant::Correct, &gen_plan(seed), false);
        sim.run();
        let mut stamps = HashSet::new();
        for h in sim.history.values() {
            for stamp in [Some(h.invoke), h.ret].into_iter().flatten() {
                assert!(
                    stamps.insert(stamp),
                    "seed {seed}: two history events share stamp {stamp}"
                );
            }
        }
    }
}

/// The injected bugs are found within 2000 seeds, replayed identically, and shrunk until no single event can go.
pub fn injected_bugs_are_found_replayed_and_shrunk() {
    for variant in [Variant::AckBeforeFsync, Variant::StaleLeaderRead] {
        let seed = hunt(variant, 2000).unwrap_or_else(|| panic!("{variant:?} was never caught"));
        let plan = gen_plan(seed);
        let r1 = run(seed, variant, &plan, true);
        let r2 = run(seed, variant, &plan, true);
        assert!(
            r1.failed() && r1.trace == r2.trace,
            "failing seed must replay identically"
        );
        let small = shrink(seed, variant, plan.clone());
        let rs = run(seed, variant, &small, false);
        assert!(rs.failed() && small.len() <= plan.len());
        for i in 0..small.len() {
            let mut without = small.clone();
            without.remove(i);
            assert!(
                !run(seed, variant, &without, false).failed(),
                "{variant:?} seed {seed}: the shrunk plan does not need event {i}"
            );
        }
        let what = r1
            .violation
            .clone()
            .unwrap_or_else(|| "history is NOT linearizable".into());
        println!("  minimal failing seed {seed}: {what}");
        println!(
            "  schedule shrunk from {} to {}; still fails: {}",
            describe(&plan),
            describe(&small),
            rs.violation
                .clone()
                .unwrap_or_else(|| "non-linearizable history".into())
        );
    }
}
