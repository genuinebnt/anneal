//! Linearizability of a single register, by the Wing and Gong search with memoization (Lowe's refinement).
//!
//! A history is linearizable if the operations can be put in one total order that (a) respects real time: if A returned
//! before B started, A comes first, and (b) is a legal sequential register run: every read returns the latest write.
//! Search: pick an operation that could go first (no other unplaced operation returned before it started), apply it to the
//! model, recurse. Memoize on (set of placed operations, register value) so equal states are not explored twice.
use crate::history::{Kind, Rec};
use std::collections::HashSet;

pub fn linearizable(h: &[Rec]) -> bool {
    assert!(h.len() <= 63, "bitmask search: split the history per key first");
    let mut seen = HashSet::new();
    go(h, 0, 0, &mut seen)
}

fn go(h: &[Rec], placed: u64, value: u64, seen: &mut HashSet<(u64, u64)>) -> bool {
    if placed.count_ones() as usize == h.len() {
        return true;
    }
    if !seen.insert((placed, value)) {
        return false; // already explored from here and it failed
    }
    // an operation may go next only if it started before every unplaced operation's return
    let min_end = (0..h.len()).filter(|i| placed >> i & 1 == 0).map(|i| h[i].end).min().unwrap();
    for i in 0..h.len() {
        if placed >> i & 1 == 1 || h[i].start > min_end {
            continue;
        }
        let next = match h[i].kind {
            Kind::Write(v) => Some(v),
            Kind::Read(v) if v == value => Some(value),
            Kind::Read(_) => None,
        };
        if let Some(nv) = next {
            if go(h, placed | 1 << i, nv, seen) {
                return true;
            }
        }
    }
    false
}

/// The referee: try every permutation. Exponential, only for tiny histories, and obviously correct.
pub fn linearizable_brute(h: &[Rec]) -> bool {
    fn perm(h: &[Rec], order: &mut Vec<usize>, used: &mut Vec<bool>) -> bool {
        if order.len() == h.len() {
            // real-time order: no later-placed op may have returned before an earlier-placed op started
            for a in 0..order.len() {
                for b in a + 1..order.len() {
                    if h[order[b]].end < h[order[a]].start {
                        return false;
                    }
                }
            }
            let mut v = 0;
            for &i in order.iter() {
                match h[i].kind {
                    Kind::Write(w) => v = w,
                    Kind::Read(r) if r == v => {}
                    Kind::Read(_) => return false,
                }
            }
            return true;
        }
        for i in 0..h.len() {
            if !used[i] {
                used[i] = true;
                order.push(i);
                let ok = perm(h, order, used);
                order.pop();
                used[i] = false;
                if ok {
                    return true;
                }
            }
        }
        false
    }
    perm(h, &mut vec![], &mut vec![false; h.len()])
}
