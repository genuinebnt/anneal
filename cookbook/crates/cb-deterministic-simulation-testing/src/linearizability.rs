//! The linearizability checker over the recorded client history, one key at a time. Timed-out PUTs may or may not have
//! happened; unfinished GETs constrain nothing.

use std::collections::{BTreeMap, HashSet};

use crate::state::HOp;

/// Wing & Gong / Lowe style search for one key: is there a total order consistent with real time under which every completed
/// GET returns the latest PUT? Timed-out PUTs may or may not have happened; incomplete GETs are dropped.
fn linearizable_key(ops: &[HOp]) -> bool {
    assert!(ops.len() <= 64);
    let all_completed: u64 = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.ret.is_some())
        .fold(0, |m, (i, _)| m | 1 << i);
    let mut memo: HashSet<(u64, i64)> = HashSet::new();
    fn dfs(ops: &[HOp], done: u64, state: i64, all: u64, memo: &mut HashSet<(u64, i64)>) -> bool {
        if done & all == all {
            return true;
        }
        if !memo.insert((done, state)) {
            return false;
        }
        let min_ret = ops
            .iter()
            .enumerate()
            .filter(|(i, o)| done >> i & 1 == 0 && o.ret.is_some())
            .map(|(_, o)| o.ret.unwrap())
            .min()
            .unwrap_or(u64::MAX);
        for (i, o) in ops.iter().enumerate() {
            if done >> i & 1 == 1 || o.invoke > min_ret {
                continue; // someone must finish before this op could even start: it cannot go first
            }
            let next = match o.put {
                Some(v) => v,
                None => {
                    if o.got.is_none() || o.got.unwrap().unwrap_or(-1) != state {
                        continue;
                    }
                    state
                }
            };
            if dfs(ops, done | 1 << i, next, all, memo) {
                return true;
            }
        }
        false
    }
    dfs(ops, 0, -1, all_completed, &mut memo)
}

pub(crate) fn linearizable(history: &BTreeMap<usize, HOp>) -> bool {
    let mut by_key: BTreeMap<u32, Vec<HOp>> = BTreeMap::new();
    for h in history.values() {
        if h.put.is_none() && h.ret.is_none() {
            continue; // an unfinished read constrains nothing
        }
        by_key.entry(h.key).or_default().push(h.clone());
    }
    by_key.values().all(|ops| linearizable_key(ops))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(put: Option<i64>, invoke: u64, ret: Option<u64>, got: Option<Option<i64>>) -> HOp {
        HOp {
            key: 0,
            put,
            started: 0,
            invoke,
            ret,
            done_at: 0,
            got,
        }
    }

    #[test]
    fn a_read_after_a_completed_write_must_see_it() {
        let w = op(Some(7), 1, Some(2), None);
        assert!(linearizable_key(&[
            w.clone(),
            op(None, 3, Some(4), Some(Some(7)))
        ]));
        assert!(
            !linearizable_key(&[w, op(None, 3, Some(4), Some(None))]),
            "a stale read"
        );
    }

    #[test]
    fn a_timed_out_write_may_or_may_not_have_happened() {
        let w = op(Some(7), 1, None, None);
        assert!(linearizable_key(&[
            w.clone(),
            op(None, 3, Some(4), Some(None))
        ]));
        assert!(linearizable_key(&[w, op(None, 3, Some(4), Some(Some(7)))]));
    }

    #[test]
    fn keys_are_checked_independently() {
        let mut h = BTreeMap::new();
        h.insert(0, op(Some(1), 1, Some(2), None));
        h.insert(
            1,
            HOp {
                key: 1,
                ..op(None, 3, Some(4), Some(Some(1)))
            },
        ); // key 1 was never written
        assert!(!linearizable(&h));
    }
}
