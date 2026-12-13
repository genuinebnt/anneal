//! Seeded random runs of each isolation level, judged by the checker (and, on small runs, by brute force).

use std::collections::BTreeSet;

use ssi_serializable_snapshot_isolation::sim::{Workload, run};
use ssi_serializable_snapshot_isolation::{Mode, check, serial::serializable};

const BIG: Workload = Workload { keys: 5, txns: 40, clients: 5, max_ops: 5, scan_pct: 15 };
const SMALL: Workload = Workload { keys: 3, txns: 5, clients: 3, max_ops: 4, scan_pct: 15 };

fn seen(mode: Mode, seeds: u64) -> (BTreeSet<&'static str>, usize) {
    let mut names = BTreeSet::new();
    let mut committed = 0;
    for seed in 0..seeds {
        let (h, stats) = run(mode, seed, &BIG);
        committed += stats.committed;
        names.extend(check(&h).names());
    }
    (names, committed)
}

#[test]
fn ssi_never_shows_an_anomaly() {
    for seed in 0..400 {
        let (h, _) = run(Mode::Serializable, seed, &BIG);
        let rep = check(&h);
        assert!(rep.valid(), "seed {seed}: {:?}", rep.anomalies);
    }
}

#[test]
fn si_shows_only_g2_and_read_committed_adds_read_skew() {
    let (si, si_commits) = seen(Mode::Snapshot, 400);
    assert_eq!(si, BTreeSet::from(["G2"]), "SI forbids G0, G1 and read skew but not write skew");
    let (rc, _) = seen(Mode::ReadCommitted, 400);
    assert!(rc.contains("G-single"), "{rc:?}");
    assert!(rc.iter().all(|n| ["G-single", "G2"].contains(n)), "RC with atomic commits has no G0 or G1: {rc:?}");
    // SSI pays for safety with aborts, but not most of the work.
    let (_, ssi_commits) = seen(Mode::Serializable, 400);
    assert!(ssi_commits * 100 >= si_commits * 60, "SSI committed {ssi_commits} of SI's {si_commits}");
}

#[test]
fn the_checker_agrees_with_brute_force_serializability_on_small_histories() {
    let mut invalid = 0;
    for mode in [Mode::ReadCommitted, Mode::Snapshot, Mode::Serializable] {
        for seed in 0..600 {
            let (h, _) = run(mode, seed, &SMALL);
            let rep = check(&h);
            let truth = serializable(&h);
            assert_eq!(rep.valid(), truth, "{mode:?} seed {seed}: checker said {:?}, brute force said serializable={truth}\n{h:#?}", rep.anomalies);
            if !truth {
                assert_ne!(mode, Mode::Serializable, "SSI produced a non-serializable history, seed {seed}");
                invalid += 1;
            }
        }
    }
    assert!(invalid > 20, "only {invalid} non-serializable histories: the comparison proved little");
}
