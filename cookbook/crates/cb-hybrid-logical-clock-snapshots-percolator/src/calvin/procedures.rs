//! Calvin's transactions: stored procedures with lock sets declared up front.
//!
//! [`execute`] is a pure function of the values under its locks, and touches only declared keys. A dependent
//! transaction (`PayViaIndex`) carries the OLLP reconnaissance result; if the index changed, it deterministically
//! returns `Restart` and touches nothing.

use std::collections::BTreeMap;

use crate::{INITIAL, Key};

#[derive(Clone, Debug, PartialEq)]
/// A transaction request, as the sequencer logs it.
pub enum Request {
    /// Move `amount` from one account to another.
    Transfer { from: Key, to: Key, amount: i64 },
    /// Dependent transaction: pay whatever account index row `index` points to. `predicted` is the OLLP reconnaissance result.
    PayViaIndex {
        from: Key,
        index: Key,
        amount: i64,
        predicted: Key,
    },
    /// Change the index row.
    Repoint { index: Key, to: Key },
    /// Read and add up the given accounts.
    Sum { keys: Vec<Key> },
}
#[derive(Clone, Copy, Debug, PartialEq)]
/// What a transaction did. Every replica must reach the same outcomes as the serial oracle.
pub enum Outcome {
    /// Committed; the amount moved, or the sum read.
    Done(i64),
    /// A transfer found too little money and changed nothing.
    InsufficientFunds,
    /// OLLP: the prediction was stale. Every replica decides this identically.
    Restart,
}
/// Accounts in the Calvin database.
pub(crate) const ACCOUNTS: u32 = 16;
/// Index rows, each pointing at an account.
pub(crate) const INDEXES: u32 = 3;
/// The key of index row 0.
pub(crate) const INDEX_BASE: Key = 1000;

/// The database: every account and index row with its value.
pub type Db = BTreeMap<Key, i64>;
/// Every account at [`INITIAL`], index row `i` pointing at account `i`.
pub fn initial_db() -> Db {
    (0..ACCOUNTS)
        .map(|k| (k, INITIAL))
        .chain((0..INDEXES).map(|i| (INDEX_BASE + i, i as i64)))
        .collect()
}
/// The declared lock set: (key, exclusive).
pub(crate) fn lock_set(r: &Request) -> BTreeMap<Key, bool> {
    let mut m = BTreeMap::new();
    let mut add = |k: Key, x: bool| *m.entry(k).or_insert(false) |= x;
    match r {
        Request::Transfer { from, to, .. } => {
            add(*from, true);
            add(*to, true);
        }
        Request::PayViaIndex {
            from,
            index,
            predicted,
            ..
        } => {
            add(*from, true);
            add(*predicted, true);
            add(INDEX_BASE + index, false);
        }
        Request::Repoint { index, .. } => add(INDEX_BASE + index, true),
        Request::Sum { keys } => keys.iter().for_each(|&k| add(k, false)),
    }
    m
}
/// Stored procedure: a pure function of the database values under its locks. It touches ONLY declared keys.
pub fn execute(db: &mut Db, r: &Request) -> Outcome {
    let locks = lock_set(r);
    let transfer = |db: &mut Db, from: Key, to: Key, amount: i64| {
        assert!(
            locks.get(&from) == Some(&true) && locks.get(&to) == Some(&true),
            "write without an exclusive lock"
        );
        if db[&from] < amount {
            return Outcome::InsufficientFunds;
        }
        *db.get_mut(&from).unwrap() -= amount;
        *db.get_mut(&to).unwrap() += amount;
        Outcome::Done(amount)
    };
    match r {
        Request::Transfer { from, to, amount } => transfer(db, *from, *to, *amount),
        Request::PayViaIndex {
            from,
            index,
            amount,
            predicted,
        } => {
            if db[&(INDEX_BASE + index)] != *predicted as i64 {
                return Outcome::Restart; // we hold the wrong account's lock: touch nothing
            }
            transfer(db, *from, *predicted, *amount)
        }
        Request::Repoint { index, to } => {
            db.insert(INDEX_BASE + index, *to as i64);
            Outcome::Done(0)
        }
        Request::Sum { keys } => Outcome::Done(keys.iter().map(|k| db[k]).sum()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_prediction_restarts_and_touches_nothing() {
        let mut db = initial_db();
        execute(&mut db, &Request::Repoint { index: 1, to: 9 });
        let before = db.clone();
        let r = Request::PayViaIndex {
            from: 0,
            index: 1,
            amount: 10,
            predicted: 1,
        };
        assert_eq!(execute(&mut db, &r), Outcome::Restart);
        assert_eq!(db, before);
        let r = Request::PayViaIndex {
            from: 0,
            index: 1,
            amount: 10,
            predicted: 9,
        };
        assert_eq!(execute(&mut db, &r), Outcome::Done(10));
        assert_eq!((db[&0], db[&9]), (90, 110));
    }

    #[test]
    fn lock_sets_are_declared_up_front() {
        let r = Request::PayViaIndex {
            from: 4,
            index: 2,
            amount: 1,
            predicted: 7,
        };
        let want: BTreeMap<Key, bool> = [(4, true), (7, true), (INDEX_BASE + 2, false)].into();
        assert_eq!(lock_set(&r), want);
        let mut db = initial_db();
        let r = Request::Transfer {
            from: 3,
            to: 5,
            amount: 101,
        };
        assert_eq!(execute(&mut db, &r), Outcome::InsufficientFunds);
    }
}
