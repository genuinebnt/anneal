//! HNSW-lite: a layered proximity graph, built once per segment and searched greedily from the top layer down.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use crate::bitmap::Bitmap;
use crate::schema::Metric;
use crate::util::Rng;

// ============================================================ HNSW-lite ============================================================
#[derive(PartialEq, Clone, Copy)]
struct Dist(f32);
impl Eq for Dist {}
impl PartialOrd for Dist {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Dist {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}
fn sort_scored(v: &mut [(f32, u32)]) {
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
}

#[derive(PartialEq)]
pub(crate) struct Graph {
    /// links[row][layer]
    pub(crate) links: Vec<Vec<Vec<u32>>>,
    pub(crate) entry: u32,
}
impl Graph {
    /// Built with full-precision distances. `seed` fixes the level assignment, so equal input gives an equal graph.
    pub(crate) fn build(
        vectors: &[f32],
        dim: usize,
        metric: Metric,
        m: usize,
        efc: usize,
        seed: u64,
    ) -> Graph {
        let n = vectors.len() / dim;
        let row = |i: u32| &vectors[i as usize * dim..(i as usize + 1) * dim];
        let mut g = Graph {
            links: Vec::with_capacity(n),
            entry: 0,
        };
        let mut rng = Rng::new(seed);
        for id in 0..n as u32 {
            let level = ((-rng.unit().ln() / (m as f64).ln()) as usize).min(12);
            g.links.push(vec![vec![]; level + 1]);
            if id == 0 {
                continue;
            }
            let q = row(id);
            let score = |x: u32| metric.distance(q, row(x));
            let top = g.links[g.entry as usize].len() - 1;
            let mut ep = g.entry;
            for layer in (level + 1..=top).rev() {
                ep = g.greedy(ep, layer, &score, &mut 0);
            }
            for layer in (0..=level.min(top)).rev() {
                let found = g.search_layer(ep, layer, efc, &score, &|_| true, &mut 0);
                ep = found[0].1;
                let cap = if layer == 0 { 2 * m } else { m };
                let chosen = Graph::select(&found, m, &|a, b| metric.distance(row(a), row(b)));
                g.links[id as usize][layer] = chosen.clone();
                for nb in chosen {
                    g.links[nb as usize][layer].push(id);
                    if g.links[nb as usize][layer].len() > cap {
                        let mut c: Vec<(f32, u32)> = g.links[nb as usize][layer]
                            .iter()
                            .map(|&x| (metric.distance(row(nb), row(x)), x))
                            .collect();
                        sort_scored(&mut c);
                        g.links[nb as usize][layer] =
                            Graph::select(&c, cap, &|a, b| metric.distance(row(a), row(b)));
                    }
                }
            }
            if level > top {
                g.entry = id;
            }
        }
        g
    }
    /// Diversity heuristic: skip a candidate that is closer to an already kept neighbour than to the node, then back-fill.
    fn select(cands: &[(f32, u32)], m: usize, between: &dyn Fn(u32, u32) -> f32) -> Vec<u32> {
        let (mut kept, mut dropped): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
        for &(dq, e) in cands {
            if kept.len() >= m {
                break;
            }
            if kept.iter().any(|&r| between(e, r) < dq) {
                dropped.push(e)
            } else {
                kept.push(e)
            }
        }
        let room = m - kept.len();
        kept.extend(dropped.into_iter().take(room));
        kept
    }
    fn greedy(
        &self,
        mut cur: u32,
        layer: usize,
        score: &dyn Fn(u32) -> f32,
        calls: &mut u64,
    ) -> u32 {
        let mut best = score(cur);
        *calls += 1;
        loop {
            let mut moved = false;
            for &n in &self.links[cur as usize][layer] {
                let d = score(n);
                *calls += 1;
                if d < best {
                    (best, cur, moved) = (d, n, true);
                }
            }
            if !moved {
                return cur;
            }
        }
    }
    /// Best-first search. Every node can be EXPANDED; only nodes passing `allow` can be RESULTS (this is in-filter search).
    fn search_layer(
        &self,
        ep: u32,
        layer: usize,
        ef: usize,
        score: &dyn Fn(u32) -> f32,
        allow: &dyn Fn(u32) -> bool,
        calls: &mut u64,
    ) -> Vec<(f32, u32)> {
        let mut seen = Bitmap::empty(self.links.len());
        seen.set(ep as usize);
        let d0 = Dist(score(ep));
        *calls += 1;
        let mut frontier = BinaryHeap::from([Reverse((d0, ep))]);
        let mut best: BinaryHeap<(Dist, u32)> = BinaryHeap::new();
        if allow(ep) {
            best.push((d0, ep));
        }
        while let Some(Reverse((d, u))) = frontier.pop() {
            if best.len() >= ef && d > best.peek().unwrap().0 {
                break;
            }
            for &v in &self.links[u as usize][layer] {
                if seen.get(v as usize) {
                    continue;
                }
                seen.set(v as usize);
                let dv = Dist(score(v));
                *calls += 1;
                if best.len() < ef || dv < best.peek().unwrap().0 {
                    frontier.push(Reverse((dv, v)));
                    if allow(v) {
                        best.push((dv, v));
                        if best.len() > ef {
                            best.pop();
                        }
                    }
                }
            }
        }
        let mut out: Vec<(f32, u32)> = best.into_iter().map(|(d, i)| (d.0, i)).collect();
        sort_scored(&mut out);
        out
    }
    pub(crate) fn search(
        &self,
        ef: usize,
        score: &dyn Fn(u32) -> f32,
        allow: &dyn Fn(u32) -> bool,
        calls: &mut u64,
    ) -> Vec<(f32, u32)> {
        let mut ep = self.entry;
        for layer in (1..self.links[ep as usize].len()).rev() {
            ep = self.greedy(ep, layer, score, calls);
        }
        self.search_layer(ep, 0, ef, score, allow, calls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Vec<f32> {
        (0..400)
            .flat_map(|i| [(i % 20) as f32, (i / 20) as f32])
            .collect()
    }

    #[test]
    fn the_same_seed_builds_the_same_graph() {
        let v = grid();
        let a = Graph::build(&v, 2, Metric::L2, 8, 40, 7);
        let b = Graph::build(&v, 2, Metric::L2, 8, 40, 7);
        assert!(a.links == b.links && a.entry == b.entry);
    }

    #[test]
    fn search_finds_the_nearest_point_of_a_grid() {
        let v = grid();
        let g = Graph::build(&v, 2, Metric::L2, 8, 40, 7);
        let q = [13.2, 7.9];
        let score = |i: u32| Metric::L2.distance(&q, &v[i as usize * 2..i as usize * 2 + 2]);
        let mut calls = 0;
        let hits = g.search(32, &score, &|_| true, &mut calls);
        assert_eq!(hits[0].1, 8 * 20 + 13);
        assert!(
            calls > 0 && calls < 400,
            "fewer distance calls than a scan: {calls}"
        );
        let only_even = g.search(32, &score, &|i| i % 2 == 0, &mut calls);
        assert!(only_even.iter().all(|(_, i)| i % 2 == 0));
    }
}
