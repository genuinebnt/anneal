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
