//! The sequencer: it cuts client requests into logged epochs, the only thing replicas agree on. It also runs one
//! reference replica serially, in sequence order: that is the oracle, and the source of fresh OLLP predictions for
//! restarted transactions.

use crate::calvin::procedures::{
    ACCOUNTS, Db, INDEX_BASE, INDEXES, Outcome, Request, execute, initial_db,
};
use crate::{INITIAL, Key, Rng};

/// The sequencer: turns client requests into logged epochs. Restarted OLLP transactions re-enter a later epoch with a fresh
/// reconnaissance read of the latest state the sequencer knows (it runs one reference replica serially for that).
pub(crate) struct Log {
    pub(crate) epochs: Vec<Vec<Request>>,
    pub(crate) serial_outcomes: Vec<Outcome>,
    pub(crate) serial_db: Db,
    pub(crate) restarts: u64,
}
pub(crate) fn sequence(seed: u64) -> Log {
    let mut rng = Rng::new(seed);
    let mut db = initial_db(); // serial execution in sequence order: THE oracle
    let mut log = Log {
        epochs: vec![],
        serial_outcomes: vec![],
        serial_db: Db::new(),
        restarts: 0,
    };
    let mut retry: Vec<Request> = vec![];
    let mut epoch = 0;
    while epoch < 12 || !retry.is_empty() {
        // reconnaissance happens BEFORE the epoch is ordered, so it can be stale by execution time
        let recon = db.clone();
        let mut batch = vec![];
        for r in retry.drain(..) {
            let Request::PayViaIndex {
                from,
                index,
                amount,
                ..
            } = r
            else {
                unreachable!()
            };
            batch.push(Request::PayViaIndex {
                from,
                index,
                amount,
                predicted: recon[&(INDEX_BASE + index)] as Key,
            });
        }
        if epoch < 12 {
            for _ in 0..1 + rng.below(14) {
                let from = rng.below(ACCOUNTS as u64) as Key;
                let amount = 1 + rng.below(80) as i64;
                let index = rng.below(INDEXES as u64) as Key;
                batch.push(match rng.below(10) {
                    0..=4 => Request::Transfer {
                        from,
                        to: (from + 1 + rng.below(ACCOUNTS as u64 - 1) as Key) % ACCOUNTS,
                        amount,
                    },
                    5 | 6 => Request::PayViaIndex {
                        from,
                        index,
                        amount,
                        predicted: recon[&(INDEX_BASE + index)] as Key,
                    },
                    7 => Request::Repoint {
                        index,
                        to: rng.below(ACCOUNTS as u64) as Key,
                    },
                    _ => Request::Sum {
                        keys: (0..ACCOUNTS).collect(),
                    },
                });
            }
        }
        for r in &batch {
            let o = execute(&mut db, r);
            if o == Outcome::Restart {
                log.restarts += 1;
                retry.push(r.clone());
            }
            if matches!(r, Request::Sum { .. }) {
                assert_eq!(o, Outcome::Done(INITIAL * ACCOUNTS as i64));
            }
            log.serial_outcomes.push(o);
        }
        log.epochs.push(batch);
        epoch += 1;
        assert!(epoch < 200, "OLLP restarts did not converge");
    }
    log.serial_db = db;
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_serial_oracle_conserves_money_and_retries_every_restart() {
        let log = sequence(42);
        let money: i64 = (0..ACCOUNTS).map(|k| log.serial_db[&k]).sum();
        assert_eq!(money, INITIAL * ACCOUNTS as i64);
        let restarts = log
            .serial_outcomes
            .iter()
            .filter(|o| **o == Outcome::Restart)
            .count();
        assert_eq!(restarts as u64, log.restarts);
        assert!(log.epochs.len() >= 12);
    }
}
