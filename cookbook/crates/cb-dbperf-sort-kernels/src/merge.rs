//! K-way merge of sorted runs: a binary heap against a loser tree.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub fn merge_heap(runs: &[Vec<u64>]) -> Vec<u64> {
    let total: usize = runs.iter().map(|r| r.len()).sum();
    let mut out = Vec::with_capacity(total);
    let mut pos = vec![0usize; runs.len()];
    let mut h = BinaryHeap::new();
    for (i, r) in runs.iter().enumerate() {
        if !r.is_empty() {
            h.push(Reverse((r[0], i)));
        }
    }
    while let Some(Reverse((v, i))) = h.pop() {
        out.push(v);
        pos[i] += 1;
        if pos[i] < runs[i].len() {
            h.push(Reverse((runs[i][pos[i]], i)));
        }
    }
    out
}

/// A tournament tree that stores the loser at each internal node, so a replay after a pop walks one
/// root path and does one comparison per level (a heap does about two).
pub struct LoserTree<'a> {
    runs: &'a [Vec<u64>],
    pos: Vec<usize>,
    k2: usize,
    tree: Vec<usize>, // tree[0] is the winner, tree[1..k2] hold losers
}

impl<'a> LoserTree<'a> {
    pub fn new(runs: &'a [Vec<u64>]) -> Self {
        let k2 = runs.len().max(1).next_power_of_two();
        let mut t = LoserTree { runs, pos: vec![0; k2], k2, tree: vec![0; k2] };
        let mut winner = vec![0usize; 2 * k2];
        for i in 0..k2 {
            winner[k2 + i] = i;
        }
        for node in (1..k2).rev() {
            let (a, b) = (winner[2 * node], winner[2 * node + 1]);
            if t.less(a, b) {
                winner[node] = a;
                t.tree[node] = b;
            } else {
                winner[node] = b;
                t.tree[node] = a;
            }
        }
        t.tree[0] = if k2 == 1 { 0 } else { winner[1] };
        t
    }

    fn head(&self, i: usize) -> Option<u64> {
        self.runs.get(i).and_then(|r| r.get(self.pos[i])).copied()
    }

    /// Does run `a`'s head come before run `b`'s? Exhausted runs sort last; ties go to the lower index.
    fn less(&self, a: usize, b: usize) -> bool {
        match (self.head(a), self.head(b)) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(x), Some(y)) => x < y || (x == y && a < b),
        }
    }

    pub fn pop(&mut self) -> Option<u64> {
        let w = self.tree[0];
        let v = self.head(w)?;
        self.pos[w] += 1;
        let mut winner = w;
        let mut node = (w + self.k2) / 2;
        while node >= 1 {
            let l = self.tree[node];
            if self.less(l, winner) {
                self.tree[node] = winner;
                winner = l;
            }
            node /= 2;
        }
        self.tree[0] = winner;
        Some(v)
    }
}

pub fn merge_loser(runs: &[Vec<u64>]) -> Vec<u64> {
    let total: usize = runs.iter().map(|r| r.len()).sum();
    let mut t = LoserTree::new(runs);
    let mut out = Vec::with_capacity(total);
    while let Some(v) = t.pop() {
        out.push(v);
    }
    out
}

/// Two sorted runs into one, a branch per output key. Appends to `out`.
pub fn merge2_branchy(a: &[u64], b: &[u64], out: &mut Vec<u64>) {
    let (mut i, mut j) = (0, 0);
    out.reserve(a.len() + b.len());
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
}

/// The same merge with the choice made by conditional selects, so random keys cannot mispredict.
pub fn merge2_branchless(a: &[u64], b: &[u64], out: &mut Vec<u64>) {
    let (mut i, mut j) = (0, 0);
    out.reserve(a.len() + b.len());
    while i < a.len() && j < b.len() {
        let (x, y) = (a[i], b[j]);
        let from_a = x <= y;
        out.push(std::hint::select_unpredictable(from_a, x, y));
        i += from_a as usize;
        j += !from_a as usize;
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
}

/// Two sorted runs into one, four keys a step, with a bitonic merge network in NEON registers. NEON has no 64-bit minimum
/// or maximum, so each compare-exchange is a compare and two bit selects over 2 lanes.
#[cfg(target_arch = "aarch64")]
pub fn merge2_neon(a: &[u64], b: &[u64], out: &mut Vec<u64>) {
    use std::arch::aarch64::*;

    #[inline(always)]
    unsafe fn exchange(x: uint64x2_t, y: uint64x2_t) -> (uint64x2_t, uint64x2_t) {
        // SAFETY: NEON is part of the AArch64 baseline.
        unsafe {
            let gt = vcgtq_u64(x, y);
            (vbslq_u64(gt, y, x), vbslq_u64(gt, x, y))
        }
    }

    /// Two ascending blocks of 4 (each two registers) to the low 4 and the high 4, both ascending.
    #[inline(always)]
    unsafe fn network(a: [uint64x2_t; 2], b: [uint64x2_t; 2]) -> ([uint64x2_t; 2], [uint64x2_t; 2]) {
        // SAFETY: NEON is part of the AArch64 baseline.
        unsafe {
            // Reverse b, so that a followed by it rises then falls (bitonic).
            let rb = [vextq_u64(b[1], b[1], 1), vextq_u64(b[0], b[0], 1)];
            let (l0, h0) = exchange(a[0], rb[0]); // 4 apart
            let (l1, h1) = exchange(a[1], rb[1]);
            let (l0, l1) = exchange(l0, l1); // 2 apart
            let (h0, h1) = exchange(h0, h1);
            let finish = |x: uint64x2_t, y: uint64x2_t| {
                let (lo, hi) = exchange(vzip1q_u64(x, x), vzip2q_u64(x, x)); // 1 apart, inside x
                let first = vzip1q_u64(lo, hi);
                let (lo, hi) = exchange(vzip1q_u64(y, y), vzip2q_u64(y, y));
                (first, vzip1q_u64(lo, hi))
            };
            let (l0, l1) = finish(l0, l1);
            let (h0, h1) = finish(h0, h1);
            ([l0, l1], [h0, h1])
        }
    }

    if a.len() < 4 || b.len() < 4 {
        return merge2_branchless(a, b, out);
    }
    let start = out.len();
    out.reserve(a.len() + b.len());
    let mut written = 0;
    let (mut i, mut j) = (4, 4);
    // SAFETY: every load reads 4 keys at an index checked to leave 4 in its run. Every store writes 4 keys that came from
    // blocks already taken from the runs, so `written + 4` never passes `a.len() + b.len()`, which is reserved.
    let high = unsafe {
        let load = |s: &[u64], at: usize| [vld1q_u64(s.as_ptr().add(at)), vld1q_u64(s.as_ptr().add(at + 2))];
        let dst = out.as_mut_ptr().add(start);
        let (mut low, mut high) = network(load(a, 0), load(b, 0));
        loop {
            vst1q_u64(dst.add(written), low[0]);
            vst1q_u64(dst.add(written + 2), low[1]);
            written += 4;
            // The next block must come from the run whose next key is smaller; if that run has fewer than 4 left, stop.
            let from_a = if i < a.len() && j < b.len() { a[i] <= b[j] } else { i < a.len() };
            let next = if from_a {
                if i + 4 > a.len() {
                    break;
                }
                i += 4;
                load(a, i - 4)
            } else {
                if j + 4 > b.len() {
                    break;
                }
                j += 4;
                load(b, j - 4)
            };
            (low, high) = network(next, high);
        }
        out.set_len(start + written);
        let mut h = [0u64; 4];
        vst1q_u64(h.as_mut_ptr(), high[0]);
        vst1q_u64(h.as_mut_ptr().add(2), high[1]);
        h
    };
    // What is left: the 4 keys held back and the rest of each run.
    let mut rest = Vec::with_capacity(4 + a.len() - i);
    merge2_branchless(&high, &a[i..], &mut rest);
    merge2_branchless(&rest, &b[j..], out);
}

pub type Merge2 = fn(&[u64], &[u64], &mut Vec<u64>);

/// The two-way merges available on this machine, by name.
pub fn merge2_kernels() -> Vec<(&'static str, Merge2)> {
    #[cfg_attr(not(target_arch = "aarch64"), allow(unused_mut))]
    let mut v: Vec<(&'static str, Merge2)> = vec![("branchy", merge2_branchy), ("branchless", merge2_branchless)];
    #[cfg(target_arch = "aarch64")]
    v.push(("NEON network", merge2_neon));
    v
}

/// K-way merge as rounds of two-way merges: `log2(k)` passes over all the data, each of them a tight kernel.
pub fn merge_cascade(runs: &[Vec<u64>], kernel: Merge2) -> Vec<u64> {
    let mut level: Vec<Vec<u64>> = runs.to_vec();
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|pair| match pair {
                [a, b] => {
                    let mut out = Vec::new();
                    kernel(a, b, &mut out);
                    out
                }
                [a] => a.clone(),
                _ => unreachable!("chunks of 2"),
            })
            .collect();
    }
    level.pop().unwrap_or_default()
}
