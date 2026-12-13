//! RECIPE 4205 (database testing): testing transactions: every interleaving, anomaly tables, a checker you can trust, loom.
//! LEVEL: advanced
//! Use in: proving what an isolation level allows and forbids, and testing code whose bugs need a specific interleaving.
//!
//! WHAT: concurrency bugs hide in schedules a random test rarely visits. Three answers. (1) For a small scenario, run ALL
//! interleavings (PostgreSQL's isolation tester does this for its `.spec` files). (2) For a big random workload, record
//! what clients saw and check the HISTORY against the isolation level's definition (Jepsen's Elle). (3) For lock-free code,
//! let a model checker enumerate every thread interleaving and memory ordering (loom).
//!
//! HOW: `Session` is a named list of steps. `explore` enumerates every merge of the sessions' steps that keeps each session's
//! own order, runs each on a fresh engine, and returns what happened: which anomalies the history contains, how many
//! transactions aborted. The engine and the Elle-style checker come from `cb-ssi-serializable-snapshot-isolation`.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-transactions`.
//!
//! Read: https://github.com/postgres/postgres/tree/master/src/test/isolation (PostgreSQL isolation tester and its specs;
//! from memory, UNVERIFIED), https://arxiv.org/abs/2003.10554 (Elle), https://jepsen.io/consistency (the hierarchy of
//! consistency models) and https://github.com/tokio-rs/loom

use ssi_serializable_snapshot_isolation::{Abort, Db, Mode, Report, check};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub enum Step {
    Read(u64),
    Scan(u64, u64),
    Append(u64, u64),
    Commit,
    Abort,
}

/// A transaction script. Its steps run in this order; other sessions' steps are interleaved between them.
#[derive(Clone, Debug)]
pub struct Session {
    pub name: &'static str,
    pub steps: Vec<Step>,
}

#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub interleavings: usize,
    /// every anomaly name seen in at least one interleaving
    pub anomalies: BTreeSet<&'static str>,
    /// the number of interleavings in which at least one session was aborted by the engine
    pub with_aborts: usize,
    /// the number of interleavings in which every session committed
    pub all_committed: usize,
}

/// All merges of `lens` that keep each sequence's order. Each merge is a list of session indexes.
pub fn interleavings(lens: &[usize]) -> Vec<Vec<usize>> {
    fn go(left: &mut Vec<usize>, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if left.iter().all(|&n| n == 0) {
            out.push(cur.clone());
            return;
        }
        for s in 0..left.len() {
            if left[s] > 0 {
                left[s] -= 1;
                cur.push(s);
                go(left, cur, out);
                cur.pop();
                left[s] += 1;
            }
        }
    }
    let mut out = Vec::new();
    go(&mut lens.to_vec(), &mut Vec::new(), &mut out);
    out
}

/// Run one interleaving. A session whose step is refused by the engine is aborted and its remaining steps are skipped.
/// An observer transaction then reads every key, so that the final order of each list is on record (Elle infers version
/// orders from lists clients read).
pub fn run_one(mode: Mode, sessions: &[Session], order: &[usize], keys: u64) -> (Report, bool) {
    let mut db = Db::new(mode);
    let mut tx: Vec<Option<usize>> = vec![None; sessions.len()];
    let mut dead = vec![false; sessions.len()];
    let mut next = vec![0usize; sessions.len()];
    let mut aborted_any = false;
    for &s in order {
        let step = sessions[s].steps[next[s]];
        next[s] += 1;
        if dead[s] {
            continue;
        }
        let t = *tx[s].get_or_insert_with(|| db.begin());
        let r: Result<(), Abort> = match step {
            Step::Read(k) => db.read(t, k).map(|_| ()),
            Step::Scan(a, b) => db.scan(t, a, b).map(|_| ()),
            Step::Append(k, v) => db.append(t, k, v),
            Step::Commit => db.commit(t).map(|_| ()),
            Step::Abort => {
                db.abort(t);
                dead[s] = true;
                Ok(())
            }
        };
        if r.is_err() {
            db.abort(t);
            dead[s] = true;
            aborted_any = true;
        }
    }
    let obs = db.begin();
    for k in 0..keys {
        db.read(obs, k).unwrap();
    }
    db.commit(obs).unwrap();
    (check(&db.history()), aborted_any)
}

pub fn explore(mode: Mode, sessions: &[Session], keys: u64) -> Outcome {
    let lens: Vec<usize> = sessions.iter().map(|s| s.steps.len()).collect();
    let mut o = Outcome::default();
    for order in interleavings(&lens) {
        let (report, aborted) = run_one(mode, sessions, &order, keys);
        o.interleavings += 1;
        o.anomalies.extend(report.names());
        o.with_aborts += aborted as usize;
        o.all_committed += !aborted as usize;
    }
    o
}
