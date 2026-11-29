//! Checks for Percolator: a crash after every step of one transfer, the write-skew demonstration, 2000 random
//! schedules against the oracle, and three injected bugs it must catch.

use std::collections::BTreeMap;

use crate::percolator::client::{Client, Kind, PState};
use crate::percolator::oracle::verify_percolator;
use crate::percolator::sim::{recover, run_percolator};
use crate::percolator::store::{Bug, PStats, Resolved, Store};

/// Crash one 3-key transfer after exactly `steps` RPCs and recover: committed iff the primary commit was among them.
pub fn check_crash_sweep() -> Vec<String> {
    let mut report = Vec::new();
    // start_ts, 3 reads, 3 prewrites, commit_ts, primary commit, 2 secondary commits = 11 steps
    const COMMIT_POINT: usize = 9;
    let mut seen = vec![];
    for steps in 0..=11 {
        let mut s = Store::new(3, Bug::None);
        let mut c = Client::new(Kind::Transfer { amount: 10 }, vec![0, 1, 2]);
        for _ in 0..steps {
            c.step(&mut s);
        }
        let at = c.boundary();
        // before the TTL expires another reader must WAIT if there is an undecided lock
        let reader_ts = s.timestamp();
        let blocked = matches!(s.read(1, reader_ts), Err(ref l) if matches!(s.resolve(1, &l.clone()), Resolved::Alive));
        assert_eq!(
            blocked,
            (6..COMMIT_POINT).contains(&steps),
            "step {steps}: key 1 is locked and undecided only between its prewrite and the commit point"
        );
        recover(&mut s);
        let end = s.timestamp();
        let values: Vec<i64> = (0..3).map(|k| s.snapshot_value(k, end)).collect();
        let committed = steps >= COMMIT_POINT;
        assert_eq!(
            values,
            if committed {
                vec![80, 110, 110]
            } else {
                vec![100, 100, 100]
            },
            "crash after {steps} steps ({at})"
        );
        assert!(s.rows.iter().all(|r| r.lock.is_none()));
        if !committed && c.state != PState::Begin {
            // the "crashed" client was only slow: it wakes up and runs on. It must not commit part of a rolled-back transaction.
            for _ in 0..20 {
                c.step(&mut s);
            }
            if steps >= 5 {
                assert_eq!(
                    c.state,
                    PState::Finished(false),
                    "a client that had prewritten its primary and was rolled back must abort"
                );
                let end = s.timestamp();
                assert_eq!(
                    (0..3).map(|k| s.snapshot_value(k, end)).collect::<Vec<_>>(),
                    vec![100, 100, 100],
                    "step {steps}: the woken client changed data"
                );
                assert!(
                    s.rows.iter().all(|r| r.lock.is_none() && r.data.len() == 1),
                    "step {steps}: the woken client left a lock or data behind"
                );
            }
        }
        seen.push(format!(
            "{steps}:{}",
            if committed { "forward" } else { "back" }
        ));
    }
    report.push(format!(
        "percolator crash sweep (steps executed before the crash -> recovery outcome): {}",
        seen.join(" ")
    ));
    report
}

/// Two on-call doctors each see two doctors on call and each signs off a DIFFERENT row. SI lets both commit.
pub fn check_write_skew() -> Vec<String> {
    let mut report = Vec::new();
    let mut s = Store::new(2, Bug::None);
    let (t1, t2) = (s.timestamp(), s.timestamp());
    let sees = |s: &Store, ts| s.read(0, ts).unwrap() + s.read(1, ts).unwrap();
    assert!(sees(&s, t1) >= 200 && sees(&s, t2) >= 200); // both: "the invariant sum >= 100 survives if I zero one row"
    s.prewrite(0, 0, t1, 0).unwrap();
    s.prewrite(1, 0, t2, 1).unwrap(); // disjoint write sets: no write-write conflict
    let (c1, c2) = (s.timestamp(), s.timestamp());
    assert!(s.commit_primary(0, t1, c1) && s.commit_primary(1, t2, c2));
    let end = s.timestamp();
    assert_eq!(s.snapshot_value(0, end) + s.snapshot_value(1, end), 0);
    report.push("write skew: both transactions commit under snapshot isolation and the invariant 'sum >= 100' is broken (sum = 0)".to_string());
    report
}

pub fn check_percolator() -> Vec<String> {
    let mut report = Vec::new();
    let mut crash_total: BTreeMap<&'static str, u64> = BTreeMap::new();
    report.push(
        "\npercolator: 2000 random schedules (5 concurrent clients, 40 transactions each)"
            .to_string(),
    );
    report.push("  accounts  schedules  started  committed(writes)  audits  ww-conflict  lock-conflict  gave-up-reading  found-own-rollback  abort%  recovery fwd/back".to_string());
    for (accounts, seeds) in [(4u32, 1..=700u64), (12, 701..=1400), (64, 1401..=2000)] {
        let mut t = PStats::default();
        let n = seeds.clone().count();
        let (mut crashed, mut pauses) = (0, 0);
        for seed in seeds {
            let mut r = run_percolator(seed, accounts, Bug::None);
            verify_percolator(&mut r).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            for (k, v) in &r.crashes {
                *crash_total.entry(k).or_default() += v;
                crashed += v;
            }
            pauses += r.pauses;
            let s = &r.store.st;
            for (dst, src) in [
                (&mut t.started, s.started),
                (&mut t.committed, s.committed),
                (&mut t.audits, s.audits),
                (&mut t.conflict_write, s.conflict_write),
                (&mut t.conflict_lock, s.conflict_lock),
                (&mut t.read_blocked, s.read_blocked),
                (&mut t.aborted_rolled_back, s.aborted_rolled_back),
                (&mut t.rolled_back, s.rolled_back),
                (&mut t.rolled_forward, s.rolled_forward),
            ] {
                *dst += src;
            }
        }
        let protocol_aborts =
            t.conflict_write + t.conflict_lock + t.read_blocked + t.aborted_rolled_back;
        let abort_rate = 100.0 * protocol_aborts as f64 / t.started as f64;
        report.push(format!(
            "  {accounts:>8}  {n:>9}  {:>7}  {:>17}  {:>6}  {:>11}  {:>13}  {:>15}  {:>23}  {abort_rate:>5.1}%  {}/{}",
            t.started,
            t.committed,
            t.audits,
            t.conflict_write,
            t.conflict_lock,
            t.read_blocked,
            t.aborted_rolled_back,
            t.rolled_forward,
            t.rolled_back
        ));
        report.push(format!(
            "            ({crashed} client crashes, {pauses} pauses)"
        ));
        assert!(
            t.committed > 0
                && t.audits > 0
                && t.rolled_back > 0
                && t.rolled_forward > 0
                && t.aborted_rolled_back > 0
        );
    }
    report.push(format!("  crashes by protocol boundary: {crash_total:?}"));
    for b in [
        "after start_ts",
        "between reads",
        "after reads, nothing written",
        "after primary prewrite",
        "between secondary prewrites",
        "all prewritten, no commit_ts",
        "has commit_ts, primary not committed",
        "primary committed, no secondary",
        "between secondary commits",
    ] {
        assert!(
            crash_total.get(b).copied().unwrap_or(0) > 0,
            "no crash ever happened at boundary '{b}'"
        );
    }
    for bug in [
        Bug::IgnorePrimary,
        Bug::NoConflictCheck,
        Bug::BlindPrimaryCommit,
    ] {
        let (mut caught, mut first) = (0, None);
        for seed in 1..=500 {
            if let Err(e) = verify_percolator(&mut run_percolator(seed, 4, bug)) {
                caught += 1;
                first.get_or_insert((seed, e));
            }
        }
        let (seed, why) = first.unwrap_or_else(|| panic!("{bug:?} was never caught"));
        report.push(format!(
            "  injected {bug:?}: caught in {caught}/500 schedules; first seed {seed}: {why}"
        ));
    }
    report
}
