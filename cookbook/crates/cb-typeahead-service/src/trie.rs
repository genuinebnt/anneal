//! The two indexes. The prefix TRIE keeps the K best term ids at every node, so a lookup is a walk of |q| nodes.
//! The TRIGRAM inverted index finds infix and typo candidates by shared trigrams; the caller verifies them.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::K;
use crate::terms::Terms;
use crate::text::gram_set;

#[derive(Clone, Default)]
struct Node {
    kids: Vec<(char, u32)>,
    top: Vec<u32>, // best K term ids in this subtree, sorted by rank
}

#[derive(Clone)]
pub(crate) struct Trie {
    nodes: Vec<Node>,
}

impl Trie {
    pub(crate) fn new() -> Trie {
        Trie {
            nodes: vec![Node::default()],
        }
    }
    /// Insert (or re-rank after a score increase) `id` in the top list of every node on its path, root included.
    pub(crate) fn promote(&mut self, norm: &str, id: u32, terms: &Terms) {
        let mut n = 0usize;
        self.touch(n, id, terms);
        for c in norm.chars() {
            n = match self.nodes[n].kids.iter().find(|(k, _)| *k == c) {
                Some(&(_, child)) => child as usize,
                None => {
                    self.nodes.push(Node::default());
                    let child = self.nodes.len() - 1;
                    self.nodes[n].kids.push((c, child as u32));
                    child
                }
            };
            self.touch(n, id, terms);
        }
    }
    fn touch(&mut self, n: usize, id: u32, terms: &Terms) {
        let top = &mut self.nodes[n].top;
        if let Some(p) = top.iter().position(|&x| x == id) {
            top.remove(p);
        }
        let pos = top.partition_point(|&x| terms.rank_cmp(x, id) == Ordering::Less);
        top.insert(pos, id);
        top.truncate(K);
    }
    pub(crate) fn find(&self, q: &str) -> &[u32] {
        let mut n = 0usize;
        for c in q.chars() {
            match self.nodes[n].kids.iter().find(|(k, _)| *k == c) {
                Some(&(_, child)) => n = child as usize,
                None => return &[],
            }
        }
        &self.nodes[n].top
    }
}

#[derive(Clone, Default)]
pub(crate) struct Trigrams {
    post: HashMap<u64, Vec<u32>>, // trigram -> sorted term ids
}

impl Trigrams {
    pub(crate) fn add(&mut self, norm: &str, id: u32) {
        let c: Vec<char> = norm.chars().collect();
        for g in gram_set(&c, true) {
            self.post.entry(g).or_default().push(id); // ids arrive in increasing order
        }
    }
    /// Terms containing EVERY inner trigram of q (necessary for a substring match); verified by the caller.
    pub(crate) fn infix_candidates(&self, q: &[char]) -> Vec<u32> {
        let mut lists: Vec<&Vec<u32>> = Vec::new();
        for g in gram_set(q, false) {
            match self.post.get(&g) {
                Some(l) => lists.push(l),
                None => return Vec::new(),
            }
        }
        lists.sort_by_key(|l| l.len()); // rarest first
        let Some((first, rest)) = lists.split_first() else {
            return Vec::new();
        };
        let mut c: Vec<u32> = (*first).clone();
        for l in rest {
            c.retain(|id| l.binary_search(id).is_ok());
        }
        c
    }
    /// Terms sharing at least `need` of q's padded trigrams, found by counting posting-list hits.
    pub(crate) fn typo_candidates(&self, q: &[char], need: usize) -> Vec<u32> {
        let mut counts: HashMap<u32, usize> = HashMap::new();
        for g in gram_set(q, true) {
            for &id in self.post.get(&g).into_iter().flatten() {
                *counts.entry(id).or_insert(0) += 1;
            }
        }
        counts
            .into_iter()
            .filter(|&(_, c)| c >= need)
            .map(|(id, _)| id)
            .collect()
    }
}
