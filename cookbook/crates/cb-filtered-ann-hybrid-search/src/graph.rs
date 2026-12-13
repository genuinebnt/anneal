//! The proximity graph: a single layer built HNSW-style with the neighbour-selection heuristic, a search that keeps
//! only matching nodes in the result but still expands through the others, and per-label medoids as extra entry points.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::collection::{AttrIndex, Collection, DIM, Filter};
use crate::{F, Rng, l2};

pub(crate) struct Graph {
    pub(crate) nbrs: Vec<Vec<usize>>,
    pub(crate) entry: usize,
    pub(crate) calls: Cell<u64>,
    cat_medoid: Vec<usize>,
    cluster_medoid: Vec<usize>,
}

impl Graph {
    fn d(&self, c: &Collection, q: &[f32], i: usize) -> f32 {
        self.calls.set(self.calls.get() + 1);
        l2(q, c.vec(i))
    }
    #[allow(clippy::needless_range_loop)] // the loop walks vector dimensions by number, as the formula does
    pub(crate) fn build(c: &Collection, m: usize, efc: usize) -> Self {
        let n = c.n();
        let mut mean = vec![0.0f32; DIM];
        for i in 0..n {
            for d in 0..DIM {
                mean[d] += c.vec(i)[d] / n as f32;
            }
        }
        let entry = (0..n)
            .min_by(|&a, &b| l2(&mean, c.vec(a)).total_cmp(&l2(&mean, c.vec(b))))
            .unwrap();
        let mut g = Graph {
            nbrs: vec![vec![]; n],
            entry,
            calls: Cell::new(0),
            cat_medoid: vec![],
            cluster_medoid: vec![],
        };
        let mut order: Vec<usize> = (0..n).collect();
        let mut rng = Rng(0x5eed);
        for i in (1..n).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let mut inserted = vec![entry];
        for &id in order.iter().filter(|&&i| i != entry) {
            let found = g.search_in(c, c.vec(id), &|_| true, efc, &[entry]);
            let chosen = g.select(c, &found, m);
            for &nb in &chosen {
                g.nbrs[id].push(nb);
                g.nbrs[nb].push(id);
                if g.nbrs[nb].len() > 2 * m {
                    let mut cand: Vec<(f32, usize)> = g.nbrs[nb]
                        .iter()
                        .map(|&x| (l2(c.vec(nb), c.vec(x)), x))
                        .collect();
                    cand.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    g.nbrs[nb] = g.select(c, &cand, 2 * m);
                }
            }
            inserted.push(id);
        }
        // medoid per label = member closest to the label's centroid: extra start nodes for correlated filters
        let medoid = |members: &[usize]| -> usize {
            let mut cen = vec![0.0f32; DIM];
            for &i in members {
                for d in 0..DIM {
                    cen[d] += c.vec(i)[d] / members.len() as f32;
                }
            }
            *members
                .iter()
                .min_by(|&&a, &&b| l2(&cen, c.vec(a)).total_cmp(&l2(&cen, c.vec(b))))
                .unwrap_or(&entry)
        };
        let ix = AttrIndex::build(c);
        g.cat_medoid = ix.by_cat.iter().map(|m| medoid(m)).collect();
        g.cluster_medoid = ix.by_cluster.iter().map(|m| medoid(m)).collect();
        g
    }
    fn select(&self, c: &Collection, cands: &[(f32, usize)], m: usize) -> Vec<usize> {
        let mut kept: Vec<(f32, usize)> = vec![];
        let mut dropped = vec![];
        for &(dq, e) in cands {
            if kept.len() >= m {
                break;
            }
            if kept.iter().any(|&(_, r)| l2(c.vec(e), c.vec(r)) < dq) {
                dropped.push(e)
            } else {
                kept.push((dq, e))
            }
        }
        let mut out: Vec<usize> = kept.into_iter().map(|k| k.1).collect();
        out.extend(dropped.into_iter().take(m - out.len()));
        out
    }
    /// Best-first search. `ok(i)` says whether node i may appear in the RESULT; every node may still be traversed.
    /// Returns up to `ef` (dist, id) nearest-first.
    pub(crate) fn search_in(
        &self,
        c: &Collection,
        q: &[f32],
        ok: &dyn Fn(usize) -> bool,
        ef: usize,
        entries: &[usize],
    ) -> Vec<(f32, usize)> {
        let mut seen = vec![false; c.n()];
        let mut cand: BinaryHeap<Reverse<(F, usize)>> = BinaryHeap::new();
        let mut res: BinaryHeap<(F, usize)> = BinaryHeap::new();
        for &e in entries {
            if !seen[e] {
                seen[e] = true;
                let d = F(self.d(c, q, e));
                cand.push(Reverse((d, e)));
                if ok(e) {
                    res.push((d, e));
                }
            }
        }
        while let Some(Reverse((d, u))) = cand.pop() {
            if res.len() >= ef && d > res.peek().unwrap().0 {
                break;
            }
            for &v in &self.nbrs[u] {
                if std::mem::replace(&mut seen[v], true) {
                    continue;
                }
                let dv = F(self.d(c, q, v));
                let worst_ok = res.len() < ef || dv < res.peek().unwrap().0;
                if worst_ok {
                    cand.push(Reverse((dv, v))); // bridges: non-matching nodes are expanded too, but only while competitive
                    if ok(v) {
                        res.push((dv, v));
                        if res.len() > ef {
                            res.pop();
                        }
                    }
                }
            }
        }
        let mut out: Vec<(f32, usize)> = res.into_iter().map(|(d, i)| (d.0, i)).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out
    }
    pub(crate) fn entries_for(&self, f: &Filter) -> Vec<usize> {
        let mut e = vec![self.entry];
        match f {
            Filter::CatEq(c) => e.push(self.cat_medoid[*c]),
            Filter::ClusterIn(s) => e.extend(s.iter().map(|c| self.cluster_medoid[*c])),
            Filter::And(a, b) => {
                e.extend(self.entries_for(a));
                e.extend(self.entries_for(b));
            }
            Filter::PriceRange(..) => {}
        }
        e.sort();
        e.dedup();
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfiltered_search_at_high_ef_finds_the_true_nearest_neighbour() {
        let mut rng = Rng(11);
        let c = Collection::make(1500, &mut rng);
        let g = Graph::build(&c, 16, 80);
        for _ in 0..20 {
            let q = c.query_vec(&mut rng);
            let exact = (0..c.n())
                .min_by(|&a, &b| l2(&q, c.vec(a)).total_cmp(&l2(&q, c.vec(b))))
                .unwrap();
            let got = g.search_in(&c, &q, &|_| true, 200, &[g.entry]);
            assert_eq!(got[0].1, exact);
        }
    }

    #[test]
    fn a_filtered_search_returns_only_matching_nodes() {
        let mut rng = Rng(12);
        let c = Collection::make(1500, &mut rng);
        let g = Graph::build(&c, 16, 80);
        let f = Filter::cluster_in(vec![3]);
        let q = c.query_vec(&mut rng);
        let got = g.search_in(&c, &q, &|i| f.matches(&c.rows[i]), 50, &g.entries_for(&f));
        assert!(!got.is_empty());
        assert!(got.iter().all(|&(_, i)| f.matches(&c.rows[i])));
    }
}
