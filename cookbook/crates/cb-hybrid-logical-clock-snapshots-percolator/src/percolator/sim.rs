//! The random schedule: five client slots on one store. Each tick picks a slot that starts a new client, crashes it
//! (no cleanup at all), pauses it past its lock TTL, or runs its next step. [`recover`] then lets ordinary readers
//! resolve whatever was left behind.

use std::collections::BTreeMap;

use crate::percolator::client::{Client, Kind, PState, Txn};
use crate::percolator::store::{Bug, Resolved, Store, TTL};
use crate::{Key, Rng};

fn pick_keys(rng: &mut Rng, accounts: u32, n: usize) -> Vec<Key> {
    let mut v: Vec<Key> = (0..accounts).collect();
    for i in 0..n {
        let j = i + rng.below((v.len() - i) as u64) as usize;
        v.swap(i, j);
    }
    v.truncate(n);
    v
}

/// One finished schedule: the store and everything the oracle needs to judge it.
pub struct PRun {
    pub(crate) store: Store,
    /// every client that ever got a start_ts, including crashed ones
    pub(crate) history: Vec<(Kind, Txn, Option<bool>)>,
    pub(crate) crashes: BTreeMap<&'static str, u64>,
    pub(crate) pauses: u64,
}

/// Runs 40 transactions (20% audits) through five client slots on `accounts` rows, with crashes and pauses.
pub fn run_percolator(seed: u64, accounts: u32, bug: Bug) -> PRun {
    let mut rng = Rng::new(seed);
    let mut store = Store::new(accounts, bug);
    let mut crashes = BTreeMap::new();
    let mut history = vec![];
    let mut pauses = 0;
    let mut slots: Vec<Option<(Client, u64)>> = (0..5).map(|_| None).collect(); // (client, paused until)
    let mut to_start = 40;
    while to_start > 0 || slots.iter().any(Option::is_some) {
        store.now += 1;
        let i = rng.below(slots.len() as u64) as usize;
        let Some((c, until)) = &mut slots[i] else {
            if to_start > 0 {
                to_start -= 1;
                let c = if rng.pm(200) {
                    Client::new(
                        Kind::Audit,
                        pick_keys(&mut rng, accounts, accounts as usize),
                    )
                } else {
                    let n = 2 + rng.below(3.min(accounts as u64 - 1)) as usize;
                    Client::new(
                        Kind::Transfer {
                            amount: 1 + rng.below(40) as i64,
                        },
                        pick_keys(&mut rng, accounts, n),
                    )
                };
                slots[i] = Some((c, 0));
            }
            continue;
        };
        if store.now < *until {
            continue;
        }
        if c.state != PState::Begin && rng.pm(25) {
            *crashes.entry(c.boundary()).or_default() += 1; // the process is gone: no cleanup whatsoever
            let (c, _) = slots[i].take().unwrap();
            history.push((c.kind, c.txn, None));
            continue;
        }
        if rng.pm(8) {
            *until = store.now + TTL / 2 + rng.below(3 * TTL); // GC pause: may outlive our locks, and we will come back
            pauses += 1;
            continue;
        }
        c.step(&mut store);
        if let PState::Finished(ok) = c.state {
            let (c, _) = slots[i].take().unwrap();
            history.push((c.kind, c.txn, Some(ok)));
        }
    }
    PRun {
        store,
        history,
        crashes,
        pauses,
    }
}

/// Recovery by ordinary readers: after every TTL has passed, reading each key resolves whatever is left.
pub(crate) fn recover(s: &mut Store) {
    s.now += 10 * TTL;
    for k in 0..s.rows.len() as u32 {
        let ts = s.timestamp();
        while let Err(lock) = s.read(k, ts) {
            assert!(
                matches!(s.resolve(k, &lock), Resolved::Cleared),
                "an expired lock must always be resolvable"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_always_gives_the_same_schedule() {
        let (a, b) = (
            run_percolator(7, 4, Bug::None),
            run_percolator(7, 4, Bug::None),
        );
        assert_eq!(a.history.len(), b.history.len());
        assert_eq!(a.crashes, b.crashes);
        assert_eq!(a.store.tso, b.store.tso);
    }

    #[test]
    fn recovery_leaves_no_lock_behind() {
        let mut r = run_percolator(3, 4, Bug::None);
        recover(&mut r.store);
        assert!(r.store.rows.iter().all(|row| row.lock.is_none()));
    }
}
