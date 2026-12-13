//! Storage: a relation is an append-only `Vec` of tuples plus a set for membership, so "delta" and "old" are index
//! ranges into it. Hash indexes map key columns to ascending tuple positions and are built on demand.

use std::collections::{HashMap, HashSet};

#[derive(Default, Clone)]
pub(crate) struct Rel {
    pub(crate) tuples: Vec<Vec<i64>>,
    pub(crate) set: HashSet<Vec<i64>>,
    idx: HashMap<Vec<usize>, HashMap<Vec<i64>, Vec<u32>>>, // key columns -> key -> ascending positions
}
impl Rel {
    pub(crate) fn insert(&mut self, t: Vec<i64>) -> bool {
        if !self.set.insert(t.clone()) {
            return false;
        }
        let pos = self.tuples.len() as u32;
        for (cols, m) in self.idx.iter_mut() {
            m.entry(cols.iter().map(|&c| t[c]).collect())
                .or_default()
                .push(pos);
        }
        self.tuples.push(t);
        true
    }
    pub(crate) fn ensure_index(&mut self, cols: &[usize]) {
        if self.idx.contains_key(cols) {
            return;
        }
        let mut m: HashMap<Vec<i64>, Vec<u32>> = HashMap::new();
        for (p, t) in self.tuples.iter().enumerate() {
            m.entry(cols.iter().map(|&c| t[c]).collect())
                .or_default()
                .push(p as u32);
        }
        self.idx.insert(cols.to_vec(), m);
    }
    /// Tuples at positions [lo,hi) whose `cols` equal `key`.
    pub(crate) fn candidates(
        &self,
        cols: &[usize],
        key: &[i64],
        lo: usize,
        hi: usize,
    ) -> Vec<&Vec<i64>> {
        if lo >= hi {
            return vec![];
        }
        if cols.is_empty() {
            return self.tuples[lo..hi].iter().collect();
        }
        let Some(pos) = self.idx[cols].get(key) else {
            return vec![];
        };
        let a = pos.partition_point(|&p| (p as usize) < lo);
        let b = pos.partition_point(|&p| (p as usize) < hi);
        pos[a..b]
            .iter()
            .map(|&p| &self.tuples[p as usize])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_deduplicate_and_indexes_answer_inside_a_range() {
        let mut r = Rel::default();
        r.insert(vec![1, 10]);
        r.ensure_index(&[0]);
        assert!(!r.insert(vec![1, 10]), "a duplicate is not stored twice");
        r.insert(vec![2, 20]);
        r.insert(vec![1, 30]); // indexed on insert: the index already exists
        let all: Vec<_> = r
            .candidates(&[0], &[1], 0, 3)
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(all, [vec![1, 10], vec![1, 30]]);
        let delta: Vec<_> = r
            .candidates(&[0], &[1], 1, 3)
            .into_iter()
            .cloned()
            .collect();
        assert_eq!(delta, [vec![1, 30]], "only positions in [lo, hi)");
        assert!(r.candidates(&[0], &[9], 0, 3).is_empty());
    }
}
