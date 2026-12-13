//! A linearizability checker for a set of independent registers (Wing and Gong's search with memoisation).
//!
//! A history is linearizable if the operations can be put in one order that (a) respects real time: if A responded before B was invoked, A
//! comes first, and (b) is a legal run of a register: each read returns the latest write before it. Write values must be unique.
use std::collections::HashSet;

pub type Key = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Write(u64),
    Read,
}

#[derive(Clone, Debug)]
pub struct Op {
    pub key: Key,
    pub kind: Kind,
    pub inv: u64,
    /// `None` while the client is still waiting: the operation may have taken effect, or not
    pub resp: Option<u64>,
    /// for a completed read: the value it returned (`None` = the key had never been written)
    pub result: Option<Option<u64>>,
}

/// Check every key's sub-history. Returns the first key whose history has no legal order.
pub fn check_linearizable(history: &[Op]) -> Result<(), Key> {
    let mut keys: Vec<Key> = history.iter().map(|o| o.key).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        // incomplete reads constrain nothing, so drop them; incomplete writes stay and are optional
        let ops: Vec<&Op> = history.iter().filter(|o| o.key == k && !(o.kind == Kind::Read && o.resp.is_none())).collect();
        assert!(ops.len() <= 40, "the checker is exponential: keep each key's history small");
        let mut bad = HashSet::new();
        if !search(&ops, 0, None, &mut bad) {
            return Err(k);
        }
    }
    Ok(())
}

fn search(ops: &[&Op], done: u64, state: Option<u64>, bad: &mut HashSet<(u64, Option<u64>)>) -> bool {
    let all_completed = ops.iter().enumerate().all(|(i, o)| done >> i & 1 == 1 || o.resp.is_none());
    if all_completed {
        return true;
    }
    if bad.contains(&(done, state)) {
        return false;
    }
    // an operation may go next if no unlinearised operation finished before it started
    let earliest_resp = ops.iter().enumerate().filter(|(i, _)| done >> i & 1 == 0).filter_map(|(_, o)| o.resp).min().unwrap_or(u64::MAX);
    for (i, o) in ops.iter().enumerate() {
        if done >> i & 1 == 1 || o.inv > earliest_resp {
            continue;
        }
        match &o.kind {
            Kind::Write(v) => {
                if search(ops, done | 1 << i, Some(*v), bad) {
                    return true;
                }
            }
            Kind::Read => {
                if o.result == Some(state) && search(ops, done | 1 << i, state, bad) {
                    return true;
                }
            }
        }
    }
    bad.insert((done, state));
    false
}
