//! The Calvin check: 2000 random logs, three replicas each (one crashes and replays), all equal to serial execution;
//! and the injected bug (lock requests in arrival order) must make replicas diverge.

use crate::Rng;
use crate::calvin::procedures::Request;
use crate::calvin::replica::replica;
use crate::calvin::sequencer::sequence;

pub fn check_calvin() -> Vec<String> {
    let mut report = Vec::new();
    let (
        mut txns,
        mut waited,
        mut restarts,
        mut reordered,
        mut max_parallel,
        mut diverged_with_bug,
        mut dependent,
    ) = (0u64, 0u64, 0u64, 0u64, 0usize, 0u64, 0u64);
    for seed in 1..=2000u64 {
        let log = sequence(seed);
        let crash = Rng::new(seed ^ 77).below(log.epochs.len() as u64) as usize;
        let replicas = [
            replica(&log, seed * 3 + 1, None, false),
            replica(&log, seed * 3 + 2, None, false),
            replica(&log, seed * 3 + 3, Some(crash), false),
        ];
        for (i, r) in replicas.iter().enumerate() {
            assert_eq!(
                r.db, log.serial_db,
                "seed {seed}: replica {i} state differs from serial execution in sequence order"
            );
            assert_eq!(
                r.outcomes, log.serial_outcomes,
                "seed {seed}: replica {i} made different commit/abort decisions"
            );
        }
        let n: usize = log.epochs.iter().map(Vec::len).sum();
        txns += n as u64;
        waited += replicas[0].waited;
        restarts += log.restarts;
        dependent += log
            .epochs
            .iter()
            .flatten()
            .filter(|r| matches!(r, Request::PayViaIndex { .. }))
            .count() as u64;
        reordered += (replicas[0].completion_order != replicas[1].completion_order) as u64;
        max_parallel = max_parallel.max(replicas[0].max_parallel);
        // the bug: lock requests issued in scheduler order instead of sequence order
        let (a, b) = (
            replica(&log, seed * 3 + 1, None, true),
            replica(&log, seed * 3 + 2, None, true),
        );
        diverged_with_bug += (a.db != b.db || a.outcomes != b.outcomes) as u64;
    }
    report.push("\ncalvin: 2000 random logs, 3 replicas each (one crashes and replays from a checkpoint): all equal serial execution".to_string());
    report.push(format!(
        "  {txns} sequenced transactions; lock-conflict rate (had to wait) {:.1}%; OLLP restarts {restarts} of {dependent} dependent attempts ({:.1}%); concurrency aborts: 0",
        100.0 * waited as f64 / txns as f64,
        100.0 * restarts as f64 / dependent as f64
    ));
    report.push(format!(
        "  replicas completed transactions in a different order in {reordered} logs; up to {max_parallel} transactions were runnable at once"
    ));
    report.push(format!(
        "  injected bug (lock requests in thread-arrival order): replicas diverged in {diverged_with_bug} of 2000 logs"
    ));
    assert!(
        waited > 0 && restarts > 0 && reordered > 1000 && max_parallel > 1 && diverged_with_bug > 0
    );
    report
}
