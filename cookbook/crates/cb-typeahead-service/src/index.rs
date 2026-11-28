//! The index: terms, trie and trigrams under one generation number. `search` merges prefix, infix and typo hits
//! into one ranked list; `oracle` computes the same answer by brute force, for the checks.

use std::collections::{HashMap, HashSet};

use crate::terms::{Op, Terms};
use crate::text::{Kind, budget, class_of, fuzzy_within, need_of, normalize};
use crate::trie::{Trie, Trigrams};

/// One suggestion: the display text, how it matched and at what edit distance.
#[derive(Clone)]
pub struct Hit {
    pub(crate) id: u32,
    pub term: String,
    pub(crate) weight: f64,
    pub kind: Kind,
    pub dist: u8,
}

#[derive(Clone)]
pub(crate) struct Index {
    pub(crate) terms: Terms,
    trie: Trie,
    tri: Trigrams,
    pub(crate) epoch: u64,
}

/// What a write did: whether the index changed, and for an add, how many terms were new or already there.
pub struct Applied {
    pub changed: bool,
    pub(crate) norms: Vec<String>,
    pub added: usize,
    pub existing: usize,
}

impl Index {
    pub(crate) fn new() -> Index {
        Index {
            terms: Terms::default(),
            trie: Trie::new(),
            tri: Trigrams::default(),
            epoch: 0,
        }
    }
    pub(crate) fn apply(&mut self, op: &Op, now: u64) -> Applied {
        let mut a = Applied {
            changed: false,
            norms: vec![],
            added: 0,
            existing: 0,
        };
        let (trie, tri) = (&mut self.trie, &mut self.tri);
        let changed = self.terms.apply(op, now, |terms, id, is_new| {
            let norm = terms.list[id as usize].norm.clone();
            trie.promote(&norm, id, terms);
            if is_new {
                tri.add(&norm, id);
                a.added += 1;
            } else {
                a.existing += 1;
            }
            a.norms.push(norm);
        });
        a.changed = changed;
        if changed {
            self.epoch += 1;
        }
        a
    }

    /// The service's answer: prefix hits from the trie, then (only if the trie could not fill `limit`) the trigram
    /// candidates verified and ordered by (distance, rank). Must equal `oracle` exactly.
    pub(crate) fn search(&self, qn: &str, limit: usize) -> Vec<Hit> {
        let mk = |id: u32, kind: Kind, dist: u8| {
            let t = &self.terms.list[id as usize];
            Hit {
                id,
                term: t.text.clone(),
                weight: t.weight,
                kind,
                dist,
            }
        };
        let pre = self.trie.find(qn);
        let mut out: Vec<Hit> = pre
            .iter()
            .take(limit)
            .map(|&id| mk(id, Kind::Prefix, 0))
            .collect();
        let qc: Vec<char> = qn.chars().collect();
        if pre.len() >= limit || qc.len() < 3 {
            return out;
        }
        let preset: HashSet<u32> = pre.iter().copied().collect();
        let mut fz: HashMap<u32, (Kind, u8)> = HashMap::new();
        for id in self.tri.infix_candidates(&qc) {
            if !preset.contains(&id) && self.terms.list[id as usize].norm.contains(qn) {
                fz.insert(id, (Kind::Infix, 0));
            }
        }
        let d = budget(qc.len());
        for id in self.tri.typo_candidates(&qc, need_of(&qc)) {
            if preset.contains(&id) || fz.contains_key(&id) {
                continue;
            }
            if let Some(dist) = fuzzy_within(&qc, &self.terms.list[id as usize].norm, d) {
                fz.insert(id, (Kind::Typo, dist as u8));
            }
        }
        let mut v: Vec<(u32, Kind, u8)> = fz.into_iter().map(|(id, (k, d))| (id, k, d)).collect();
        v.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| self.terms.rank_cmp(a.0, b.0)));
        out.extend(
            v.into_iter()
                .take(limit - out.len())
                .map(|(id, k, d)| mk(id, k, d)),
        );
        out
    }
}

/// Brute-force reference: classify EVERY term with `class_of`, sort by (prefix first, distance, rank), take `limit`.
pub(crate) fn oracle(terms: &Terms, q: &str, limit: usize) -> Vec<(u32, Kind, u8)> {
    let qn = normalize(q);
    let mut v: Vec<(u32, Kind, u8)> = (0..terms.list.len() as u32)
        .filter_map(|id| class_of(&qn, &terms.list[id as usize].norm).map(|(k, d)| (id, k, d)))
        .collect();
    v.sort_by(|a, b| {
        (a.1 != Kind::Prefix)
            .cmp(&(b.1 != Kind::Prefix))
            .then(a.2.cmp(&b.2))
            .then_with(|| terms.rank_cmp(a.0, b.0))
    });
    v.truncate(limit);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(terms: &[(&str, u32)]) -> Index {
        let mut idx = Index::new();
        idx.apply(
            &Op::Add(terms.iter().map(|(t, c)| (t.to_string(), *c)).collect()),
            0,
        );
        idx
    }

    #[test]
    fn prefix_hits_come_first_then_infix_and_typo_hits_by_distance() {
        let idx = index(&[("rust", 1), ("trust", 50), ("rusty", 2), ("ruts", 99)]);
        let got: Vec<(String, Kind, u8)> = idx
            .search("rust", 10)
            .into_iter()
            .map(|h| (h.term, h.kind, h.dist))
            .collect();
        assert_eq!(
            got,
            [
                ("rusty".into(), Kind::Prefix, 0),
                ("rust".into(), Kind::Prefix, 0),
                ("trust".into(), Kind::Infix, 0),
                ("ruts".into(), Kind::Typo, 1),
            ]
        );
    }

    #[test]
    fn every_change_moves_the_generation_and_an_unknown_event_does_not() {
        let mut idx = index(&[("rust", 1)]);
        let e = idx.epoch;
        assert!(idx.apply(&Op::Event("rust".into()), 0).changed);
        assert_eq!(idx.epoch, e + 1);
        assert!(!idx.apply(&Op::Event("nope".into()), 0).changed);
        assert_eq!(idx.epoch, e + 1);
        let a = idx.apply(&Op::Add(vec![("Rust".into(), 1), ("go".into(), 1)]), 0);
        assert_eq!(
            (a.added, a.existing),
            (1, 1),
            "Rust folds to the existing rust"
        );
    }
}
