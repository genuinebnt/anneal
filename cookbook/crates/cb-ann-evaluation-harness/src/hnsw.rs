//! The third index: a small HNSW with layered links, greedy descent and a best-first search at layer 0.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::Rng;
use crate::data::{F, Hits, Mat, l2, sort_hits};
use crate::index::AnnIndex;

/// A small HNSW: geometric level assignment, greedy descent through the upper layers, best-first search with `ef` at layer 0,
/// neighbour selection by the diversity heuristic (keep a candidate only if it is closer to the new node than to any kept neighbour).
pub(crate) struct HnswLite {
    /// links[node][layer]
    links: Vec<Vec<Vec<u32>>>,
    entry: u32,
}

impl HnswLite {
    pub(crate) fn build(data: &Mat, m: usize, efc: usize, rng: &mut Rng) -> Self {
        let mut h = HnswLite {
            links: Vec::with_capacity(data.n),
            entry: 0,
        };
        let level_mult = 1.0 / (m as f64).ln();
        for id in 0..data.n {
            let level = (-rng.unit().ln() * level_mult) as usize;
            h.links.push(vec![vec![]; level + 1]);
            if id == 0 {
                continue;
            }
            let q = data.row(id);
            let top = h.links[h.entry as usize].len() - 1;
            let mut cost = 0;
            let mut ep = h.entry;
            for layer in (level + 1..=top).rev() {
                ep = h.greedy(data, q, ep, layer, &mut cost);
            }
            for layer in (0..=level.min(top)).rev() {
                let found = h.search_layer(data, q, ep, efc, layer, &mut cost);
                ep = found[0].1;
                let cap = if layer == 0 { 2 * m } else { m };
                let chosen = h.select(data, &found, m);
                h.links[id][layer] = chosen.clone();
                for nb in chosen {
                    let nb = nb as usize;
                    h.links[nb][layer].push(id as u32);
                    if h.links[nb][layer].len() > cap {
                        let mut c: Hits = h.links[nb][layer]
                            .iter()
                            .map(|&x| (l2(data.row(nb), data.row(x as usize)), x))
                            .collect();
                        sort_hits(&mut c);
                        h.links[nb][layer] = h.select(data, &c, cap);
                    }
                }
            }
            if level > top {
                h.entry = id as u32;
            }
        }
        h
    }
    fn select(&self, data: &Mat, cands: &Hits, m: usize) -> Vec<u32> {
        let (mut kept, mut dropped): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
        for &(dq, e) in cands {
            if kept.len() >= m {
                break;
            }
            if kept
                .iter()
                .any(|&r| l2(data.row(e as usize), data.row(r as usize)) < dq)
            {
                dropped.push(e)
            } else {
                kept.push(e)
            }
        }
        let room = m - kept.len();
        kept.extend(dropped.into_iter().take(room));
        kept
    }
    fn greedy(&self, data: &Mat, q: &[f32], mut cur: u32, layer: usize, cost: &mut usize) -> u32 {
        let mut best = l2(q, data.row(cur as usize));
        *cost += 1;
        loop {
            let mut moved = false;
            for &n in &self.links[cur as usize][layer] {
                let d = l2(q, data.row(n as usize));
                *cost += 1;
                if d < best {
                    (best, cur, moved) = (d, n, true);
                }
            }
            if !moved {
                return cur;
            }
        }
    }
    fn search_layer(
        &self,
        data: &Mat,
        q: &[f32],
        ep: u32,
        ef: usize,
        layer: usize,
        cost: &mut usize,
    ) -> Hits {
        let mut seen = vec![false; data.n];
        seen[ep as usize] = true;
        let d0 = F(l2(q, data.row(ep as usize)));
        *cost += 1;
        let mut cand = BinaryHeap::from([Reverse((d0, ep))]);
        let mut res = BinaryHeap::from([(d0, ep)]);
        while let Some(Reverse((d, u))) = cand.pop() {
            if res.len() >= ef && d > res.peek().unwrap().0 {
                break;
            }
            for &v in &self.links[u as usize][layer] {
                if std::mem::replace(&mut seen[v as usize], true) {
                    continue;
                }
                let dv = F(l2(q, data.row(v as usize)));
                *cost += 1;
                if res.len() < ef || dv < res.peek().unwrap().0 {
                    cand.push(Reverse((dv, v)));
                    res.push((dv, v));
                    if res.len() > ef {
                        res.pop();
                    }
                }
            }
        }
        let mut out: Hits = res.into_iter().map(|(d, i)| (d.0, i)).collect();
        sort_hits(&mut out);
        out
    }
}

impl AnnIndex for HnswLite {
    fn name(&self) -> &'static str {
        "hnsw-lite"
    }
    fn efforts(&self) -> Vec<usize> {
        vec![10, 20, 40, 80, 160, 320]
    }
    fn search(&self, data: &Mat, q: &[f32], k: usize, effort: usize) -> (Hits, usize) {
        let mut cost = 0;
        let mut ep = self.entry;
        for layer in (1..self.links[self.entry as usize].len()).rev() {
            ep = self.greedy(data, q, ep, layer, &mut cost);
        }
        let mut r = self.search_layer(data, q, ep, effort.max(k), 0, &mut cost);
        r.truncate(k);
        (r, cost)
    }
    fn extra_bytes(&self) -> usize {
        self.links.iter().flatten().map(|l| l.len() * 4).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::clusters;

    #[test]
    fn every_stored_vector_finds_itself_first() {
        let mut rng = Rng::new(5);
        let data = clusters(400, 8, 6, 2.0, 1.0, &mut rng);
        let h = HnswLite::build(&data, 8, 40, &mut rng);
        for i in (0..data.n).step_by(7) {
            let (hits, cost) = h.search(&data, data.row(i), 1, 40);
            assert_eq!(hits[0], (0.0, i as u32));
            assert!(
                cost < data.n,
                "a graph search touches fewer than every vector"
            );
        }
    }
}
