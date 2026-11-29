//! Section 5: the BK-tree for a discrete metric (edit distance): children are keyed by their distance to the parent,
//! and the triangle inequality lets a radius-r query skip every child whose key is more than r from the query's
//! distance.

use crate::metrics::levenshtein;

pub struct BkTree {
    pub(crate) words: Vec<String>,
    kids: Vec<Vec<(usize, usize)>>, // per node: (distance to parent, child)
}

#[allow(clippy::new_without_default)] // kept as in the old file: an empty tree is built with `new`
impl BkTree {
    pub fn new() -> Self {
        BkTree {
            words: vec![],
            kids: vec![],
        }
    }
    pub fn insert(&mut self, w: &str) {
        self.words.push(w.to_string());
        self.kids.push(vec![]);
        let id = self.words.len() - 1;
        if id == 0 {
            return;
        }
        let mut cur = 0;
        loop {
            let d = levenshtein(w.as_bytes(), self.words[cur].as_bytes());
            if d == 0 {
                self.words.pop();
                self.kids.pop();
                return; // duplicate
            }
            match self.kids[cur].iter().find(|&&(kd, _)| kd == d) {
                Some(&(_, child)) => cur = child,
                None => {
                    self.kids[cur].push((d, id));
                    return;
                }
            }
        }
    }
    /// All words within edit distance r; returns (matches, distance evaluations).
    pub fn query(&self, q: &str, r: usize) -> (Vec<String>, u64) {
        let root = (!self.words.is_empty()).then_some(0usize);
        let (mut out, mut calls, mut stack) = (vec![], 0, Vec::from_iter(root));
        while let Some(c) = stack.pop() {
            let d = levenshtein(q.as_bytes(), self.words[c].as_bytes());
            calls += 1;
            if d <= r {
                out.push(self.words[c].clone());
            }
            for &(kd, child) in &self.kids[c] {
                if kd.saturating_add(r) >= d && kd <= d.saturating_add(r) {
                    stack.push(child); // triangle inequality: |kd - d| <= r
                }
            }
        }
        (out, calls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duplicate_word_is_stored_once() {
        let mut bk = BkTree::new();
        for w in ["book", "back", "book"] {
            bk.insert(w);
        }
        assert_eq!(bk.words.len(), 2);
    }

    #[test]
    fn the_query_returns_exactly_the_words_within_the_radius() {
        let mut bk = BkTree::new();
        for w in [
            "book", "books", "cake", "boo", "cape", "boon", "cook", "cart",
        ] {
            bk.insert(w);
        }
        let (mut got, evals) = bk.query("book", 1);
        got.sort();
        assert_eq!(got, ["boo", "book", "books", "boon", "cook"]);
        assert!(evals <= 8);
    }
}
