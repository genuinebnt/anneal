//! Smallest k of n: a bounded max-heap, a partial sort, and a full sort.

use std::collections::BinaryHeap;

pub fn heap(v: &[u64], k: usize) -> Vec<u64> {
    if k == 0 {
        return vec![];
    }
    let mut h: BinaryHeap<u64> = BinaryHeap::with_capacity(k + 1);
    for &x in v {
        if h.len() < k {
            h.push(x);
        } else if x < *h.peek().unwrap() {
            h.pop();
            h.push(x);
        }
    }
    h.into_sorted_vec()
}

pub fn partial(v: &[u64], k: usize) -> Vec<u64> {
    if k == 0 {
        return vec![];
    }
    let mut c = v.to_vec();
    if k < c.len() {
        c.select_nth_unstable(k - 1);
        c.truncate(k);
    }
    c.sort_unstable();
    c
}

pub fn full(v: &[u64], k: usize) -> Vec<u64> {
    let mut c = v.to_vec();
    c.sort_unstable();
    c.truncate(k);
    c
}

/// A threshold filter: one cheap pass drops keys above a sampled bound, then a partial sort runs on the survivors.
/// Falls back to `partial` when too few survive.
pub fn sample_filter(v: &[u64], k: usize) -> Vec<u64> {
    if k == 0 || v.len() < 64 * k.max(16) {
        return partial(v, k);
    }
    let step = v.len() / (64 * k.max(16));
    let mut s: Vec<u64> = v.iter().step_by(step.max(1)).copied().collect();
    let idx = (s.len() * 4 * k / v.len()).min(s.len() - 1); // about 4k survivors expected
    s.select_nth_unstable(idx);
    let bound = s[idx];
    let surv: Vec<u64> = v.iter().copied().filter(|&x| x <= bound).collect();
    if surv.len() < k {
        return partial(v, k);
    }
    partial(&surv, k)
}
