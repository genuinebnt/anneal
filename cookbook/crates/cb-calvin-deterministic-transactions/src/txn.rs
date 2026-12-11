//! Transactions as stored procedures. Calvin needs the read and write sets before the transaction runs, so each transaction carries them.
use std::collections::BTreeMap;

pub type Key = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum Proc {
    /// `key = val`
    Put { key: Key, val: i64 },
    /// `key += delta`
    Add { key: Key, delta: i64 },
    /// move `amount` from one key to another; aborts when `from` holds less than `amount`
    Transfer { from: Key, to: Key, amount: i64 },
    /// `dst = sum(srcs)`
    SumInto { srcs: Vec<Key>, dst: Key },
    /// `target += delta` where the target is the value stored at `idx`. The write set depends on data, so the client predicted it
    /// (a reconnaissance read) and the transaction aborts for a restart when the prediction no longer holds.
    Indirect { idx: Key, predicted: Key, delta: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Committed,
    /// the procedure decided, from the values it read, not to write anything; every replica decides the same
    Aborted(&'static str),
    /// the predicted write set was stale; the client must run the reconnaissance again and resubmit
    Restart,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Txn {
    pub id: u64,
    pub proc: Proc,
    pub reads: Vec<Key>,
    pub writes: Vec<Key>,
}

impl Txn {
    pub fn new(id: u64, proc: Proc) -> Txn {
        let (reads, writes) = match &proc {
            Proc::Put { key, .. } => (vec![], vec![*key]),
            Proc::Add { key, .. } => (vec![*key], vec![*key]),
            Proc::Transfer { from, to, .. } => {
                assert_ne!(from, to, "a transfer needs two different keys");
                (vec![*from, *to], vec![*from, *to])
            }
            Proc::SumInto { srcs, dst } => (srcs.clone(), vec![*dst]),
            Proc::Indirect { idx, predicted, .. } => {
                assert_ne!(idx, predicted);
                (vec![*idx, *predicted], vec![*predicted])
            }
        };
        Txn { id, proc, reads, writes }
    }
}

/// Run the procedure against the values it reads. A pure function: the same values give the same outcome and the same writes on every
/// replica, which is the whole point.
pub fn run_proc(t: &Txn, v: &dyn Fn(Key) -> i64) -> (Outcome, Vec<(Key, i64)>) {
    match &t.proc {
        Proc::Put { key, val } => (Outcome::Committed, vec![(*key, *val)]),
        Proc::Add { key, delta } => (Outcome::Committed, vec![(*key, v(*key) + delta)]),
        Proc::Transfer { from, to, amount } => {
            if v(*from) < *amount {
                (Outcome::Aborted("insufficient funds"), vec![])
            } else {
                (Outcome::Committed, vec![(*from, v(*from) - amount), (*to, v(*to) + amount)])
            }
        }
        Proc::SumInto { srcs, dst } => (Outcome::Committed, vec![(*dst, srcs.iter().map(|k| v(*k)).sum())]),
        Proc::Indirect { idx, predicted, delta } => {
            if v(*idx) as u64 != *predicted {
                (Outcome::Restart, vec![])
            } else {
                (Outcome::Committed, vec![(*predicted, v(*predicted) + delta)])
            }
        }
    }
}

/// The oracle: run the log one transaction at a time on one map.
pub fn serial_execute(log: &[Txn], initial: &BTreeMap<Key, i64>) -> (BTreeMap<Key, i64>, Vec<Outcome>) {
    let mut db = initial.clone();
    let mut outs = Vec::with_capacity(log.len());
    for t in log {
        let (o, w) = run_proc(t, &|k| db.get(&k).copied().unwrap_or(0));
        for (k, val) in w {
            db.insert(k, val);
        }
        outs.push(o);
    }
    (db, outs)
}
