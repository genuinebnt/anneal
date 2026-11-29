//! A replica: it runs every logged epoch through the lock manager, with a seeded "thread scheduler" that may finish any
//! ready transaction next. With `crash_in`, it dies part-way through an epoch and replays from its last checkpoint.

use std::collections::BTreeMap;

use crate::calvin::lock_manager::LockManager;
use crate::calvin::procedures::{Db, Outcome, Request, execute, initial_db, lock_set};
use crate::calvin::sequencer::Log;
use crate::{Key, Rng};

pub(crate) struct Executed {
    pub(crate) db: Db,
    pub(crate) outcomes: Vec<Outcome>,
    pub(crate) waited: u64,
    pub(crate) max_parallel: usize,
    pub(crate) completion_order: Vec<usize>,
}
/// Execute one batch on a replica. `rng` models the OS thread scheduler: any ready transaction may finish next.
/// `shuffle_requests` is the injected bug: lock requests are issued in a scheduler-dependent order.
fn run_batch(
    db: &mut Db,
    batch: &[Request],
    base: usize,
    rng: &mut Rng,
    shuffle_requests: bool,
    out: &mut Executed,
) {
    let mut lm = LockManager::default();
    let sets: Vec<BTreeMap<Key, bool>> = batch.iter().map(lock_set).collect();
    let mut order: Vec<usize> = (0..batch.len()).collect();
    if shuffle_requests {
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i as u64 + 1) as usize);
        }
    }
    let (mut next, mut done) = (0, 0);
    let mut results = vec![None; batch.len()];
    while done < batch.len() {
        // interleave lock acquisition (the single lock-manager thread) with execution (the workers)
        if next < batch.len() && (lm.ready.is_empty() || rng.pm(500)) {
            let i = order[next];
            lm.request(i, &sets[i]);
            next += 1;
            continue;
        }
        assert!(
            !lm.ready.is_empty(),
            "deadlock: impossible when requests are queued in one global order"
        );
        out.max_parallel = out.max_parallel.max(lm.ready.len());
        // everything simultaneously ready must be pairwise compatible
        for (a, &x) in lm.ready.iter().enumerate() {
            for &y in &lm.ready[a + 1..] {
                assert!(
                    sets[x]
                        .iter()
                        .all(|(k, &wx)| sets[y].get(k).is_none_or(|&wy| !wx && !wy)),
                    "conflicting transactions granted together"
                );
            }
        }
        let pick = rng.below(lm.ready.len() as u64) as usize;
        let i = lm.ready.swap_remove(pick);
        results[i] = Some(execute(db, &batch[i]));
        out.completion_order.push(base + i);
        lm.release(i, &sets[i]);
        done += 1;
    }
    out.outcomes.extend(results.into_iter().map(Option::unwrap));
    out.waited += lm.had_to_wait;
}

/// Run the whole log. With `crash_in`, the replica dies part-way through that epoch and replays from the last checkpoint.
pub(crate) fn replica(
    log: &Log,
    seed: u64,
    crash_in: Option<usize>,
    shuffle_requests: bool,
) -> Executed {
    let mut rng = Rng::new(seed);
    let mut out = Executed {
        db: initial_db(),
        outcomes: vec![],
        waited: 0,
        max_parallel: 0,
        completion_order: vec![],
    };
    let mut checkpoint = (0usize, out.db.clone(), 0usize); // (epoch, state, outcomes so far)
    let mut crash_in = crash_in;
    let mut e = 0;
    while e < log.epochs.len() {
        if e % 4 == 0 {
            checkpoint = (e, out.db.clone(), out.outcomes.len());
        }
        let batch = &log.epochs[e];
        let mut db = std::mem::take(&mut out.db);
        if crash_in == Some(e) {
            // half-executed epoch, then the process dies: its memory is discarded
            let cut = rng.below(batch.len() as u64) as usize;
            for r in &batch[..cut] {
                execute(&mut db, r);
            }
            crash_in = None;
            e = checkpoint.0;
            out.db = checkpoint.1.clone();
            out.outcomes.truncate(checkpoint.2);
            continue;
        }
        let base = out.outcomes.len();
        run_batch(&mut db, batch, base, &mut rng, shuffle_requests, &mut out);
        out.db = db;
        e += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calvin::sequencer::sequence;

    #[test]
    fn any_thread_schedule_and_a_crash_reach_the_serial_state() {
        let log = sequence(5);
        for (seed, crash) in [
            (1, None),
            (2, None),
            (3, Some(0)),
            (4, Some(log.epochs.len() - 1)),
        ] {
            let r = replica(&log, seed, crash, false);
            assert_eq!(r.db, log.serial_db, "seed {seed}");
            assert_eq!(r.outcomes, log.serial_outcomes, "seed {seed}");
        }
    }
}
