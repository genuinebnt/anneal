//! Ranking: the BM25 settings, a hit ordered by score with a deterministic tie-break, and the top-k min-heap.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

// ---------- ranking ----------

#[derive(Debug, Clone, Copy)]
pub struct Bm25 {
    pub(crate) k1: f64,
    pub(crate) b: f64,
}

impl Bm25 {
    /// `k1` sets how fast repeated words stop adding to a score; `b` (0 to 1) how much a long document is penalised.
    pub fn new(k1: f64, b: f64) -> Bm25 {
        Bm25 { k1, b }
    }
}

/// Heap entry ordered by score, ties broken so the LOWER doc id is "greater" (deterministic output).
#[derive(Debug)]
pub struct Ranked {
    pub(crate) score: f64,
    pub(crate) doc: u32,
}
impl Ranked {
    /// The global id of the document.
    pub fn doc(&self) -> u32 {
        self.doc
    }
    /// Its BM25 score; 0 when only words that add nothing to a score (wildcards, negated terms) matched.
    pub fn score(&self) -> f64 {
        self.score
    }
}
/// Equality must agree with `Ord`; a derived one would compare the floats with `==`, which disagrees on NaN and -0.0.
impl PartialEq for Ranked {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Ranked {}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Ranked {
    fn cmp(&self, o: &Self) -> Ordering {
        self.score.total_cmp(&o.score).then(o.doc.cmp(&self.doc))
    }
}

/// Keep the k best in a MIN-heap (via `Reverse`): O(n log k), popping the current worst when it overflows.
pub(crate) fn top_k(scores: impl Iterator<Item = (u32, f64)>, k: usize) -> Vec<Ranked> {
    let mut heap = BinaryHeap::new();
    for (doc, score) in scores {
        heap.push(Reverse(Ranked { score, doc }));
        if heap.len() > k {
            heap.pop();
        }
    }
    heap.into_sorted_vec()
        .into_iter()
        .map(|Reverse(r)| r)
        .collect() // ascending Reverse = best first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_k_keeps_the_best_and_breaks_ties_by_the_lower_doc() {
        let scores = [(4, 1.0), (7, 3.0), (2, 3.0), (9, 0.5), (1, 2.0)];
        let best: Vec<(u32, f64)> = top_k(scores.into_iter(), 3)
            .iter()
            .map(|r| (r.doc(), r.score()))
            .collect();
        assert_eq!(best, [(2, 3.0), (7, 3.0), (1, 2.0)]);
        assert!(top_k(std::iter::empty(), 5).is_empty());
    }

    #[test]
    fn equality_follows_the_total_order_of_floats() {
        let r = |score| Ranked { score, doc: 1 };
        assert_eq!(r(f64::NAN), r(f64::NAN));
        assert_ne!(r(0.0), r(-0.0));
        assert!(r(1.0) > r(0.5));
    }
}
