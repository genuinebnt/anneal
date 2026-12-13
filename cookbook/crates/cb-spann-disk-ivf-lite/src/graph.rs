//! The DiskANN-style baseline: a graph with R = 24 links, an in-RAM SQ8 copy of the vectors for navigation, and one
//! record per node on the device, so expanding a node costs one block read.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use crate::data::Mat;
use crate::device::{BLOCK, Device};
use crate::{F, Rng, l2};

const R: usize = 24;
pub(crate) struct Graph {
    nbrs: Vec<Vec<u32>>,
    entry: u32,
}

impl Graph {
    #[allow(clippy::needless_range_loop)] // the loop walks vector dimensions by number, as the formula does
    pub(crate) fn build(data: &Mat, m: usize, efc: usize) -> Graph {
        let n = data.n;
        let mut mean = vec![0.0f32; data.dim];
        for i in 0..n {
            for d in 0..data.dim {
                mean[d] += data.row(i)[d] / n as f32;
            }
        }
        let entry = (0..n)
            .min_by(|&a, &b| l2(&mean, data.row(a)).total_cmp(&l2(&mean, data.row(b))))
            .unwrap() as u32;
        let mut g = Graph {
            nbrs: vec![vec![]; n],
            entry,
        };
        let mut order: Vec<usize> = (0..n).filter(|&i| i as u32 != entry).collect();
        let mut rng = Rng(77);
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        for id in order {
            let found = g.search(data, data.row(id), efc);
            let chosen = g.select(data, &found, m);
            for nb in chosen {
                g.nbrs[id].push(nb);
                g.nbrs[nb as usize].push(id as u32);
                if g.nbrs[nb as usize].len() > 2 * m {
                    let mut c: Vec<(f32, u32)> = g.nbrs[nb as usize]
                        .iter()
                        .map(|&x| (l2(data.row(nb as usize), data.row(x as usize)), x))
                        .collect();
                    c.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    g.nbrs[nb as usize] = g.select(data, &c, 2 * m);
                }
            }
        }
        g
    }
    fn select(&self, data: &Mat, cands: &[(f32, u32)], m: usize) -> Vec<u32> {
        let (mut kept, mut dropped): (Vec<(f32, u32)>, Vec<u32>) = (vec![], vec![]);
        for &(dq, e) in cands {
            if kept.len() >= m {
                break;
            }
            if kept
                .iter()
                .any(|&(_, r)| l2(data.row(e as usize), data.row(r as usize)) < dq)
            {
                dropped.push(e)
            } else {
                kept.push((dq, e))
            }
        }
        let mut out: Vec<u32> = kept.into_iter().map(|k| k.1).collect();
        let room = m - out.len();
        out.extend(dropped.into_iter().take(room));
        out
    }
    fn search(&self, data: &Mat, q: &[f32], ef: usize) -> Vec<(f32, u32)> {
        let mut seen = vec![false; data.n];
        let mut cand: BinaryHeap<Reverse<(F, u32)>> = BinaryHeap::new();
        let mut res: BinaryHeap<(F, u32)> = BinaryHeap::new();
        seen[self.entry as usize] = true;
        let d0 = F(l2(q, data.row(self.entry as usize)));
        cand.push(Reverse((d0, self.entry)));
        res.push((d0, self.entry));
        while let Some(Reverse((d, u))) = cand.pop() {
            if res.len() >= ef && d > res.peek().unwrap().0 {
                break;
            }
            for &v in &self.nbrs[u as usize] {
                if std::mem::replace(&mut seen[v as usize], true) {
                    continue;
                }
                let dv = F(l2(q, data.row(v as usize)));
                if res.len() < ef || dv < res.peek().unwrap().0 {
                    cand.push(Reverse((dv, v)));
                    res.push((dv, v));
                    if res.len() > ef {
                        res.pop();
                    }
                }
            }
        }
        let mut out: Vec<(f32, u32)> = res.into_iter().map(|(d, i)| (d.0, i)).collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out
    }
}
pub(crate) struct DiskGraph {
    dim: usize,
    entry: u32,
    rec_bytes: usize,
    pub(crate) per_block: usize,
    pub(crate) dev: Device,
    mins: Vec<f32>,
    steps: Vec<f32>,
    pub(crate) sq: Vec<u8>, // in-RAM navigation copy
}

impl DiskGraph {
    pub(crate) fn build(data: &Mat, g: &Graph) -> DiskGraph {
        let dim = data.dim;
        let rec_bytes = 4 + 4 * 2 * 12 + dim * 4; // degree + up to 24 links + vector
        let per_block = BLOCK / rec_bytes; // records never straddle a block
        let blocks = data.n.div_ceil(per_block);
        let mut bytes = vec![0u8; blocks * BLOCK];
        for i in 0..data.n {
            let off = (i / per_block) * BLOCK + (i % per_block) * rec_bytes;
            let nb = &g.nbrs[i];
            assert!(nb.len() <= R);
            bytes[off..off + 4].copy_from_slice(&(nb.len() as u32).to_le_bytes());
            for (j, x) in nb.iter().enumerate() {
                bytes[off + 4 + 4 * j..off + 8 + 4 * j].copy_from_slice(&x.to_le_bytes());
            }
            for (j, x) in data.row(i).iter().enumerate() {
                bytes[off + 4 + 4 * R + 4 * j..off + 8 + 4 * R + 4 * j]
                    .copy_from_slice(&x.to_le_bytes());
            }
        }
        let (mut mins, mut maxs) = (vec![f32::INFINITY; dim], vec![f32::NEG_INFINITY; dim]);
        for i in 0..data.n {
            for d in 0..dim {
                mins[d] = mins[d].min(data.row(i)[d]);
                maxs[d] = maxs[d].max(data.row(i)[d]);
            }
        }
        let steps: Vec<f32> = (0..dim)
            .map(|d| ((maxs[d] - mins[d]) / 255.0).max(1e-9))
            .collect();
        let sq = (0..data.n)
            .flat_map(|i| {
                (0..dim)
                    .map(|d| {
                        ((data.row(i)[d] - mins[d]) / steps[d])
                            .round()
                            .clamp(0.0, 255.0) as u8
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        DiskGraph {
            dim,
            entry: g.entry,
            rec_bytes,
            per_block,
            dev: Device::new(bytes),
            mins,
            steps,
            sq,
        }
    }
    fn sq_dist(&self, q: &[f32], id: u32) -> f32 {
        let c = &self.sq[id as usize * self.dim..(id as usize + 1) * self.dim];
        (0..self.dim)
            .map(|d| (q[d] - (self.mins[d] + c[d] as f32 * self.steps[d])).powi(2))
            .sum()
    }
    /// Beam search with list size `l`; one device request per expanded node. Returns (top-k by exact distance, expansions).
    pub(crate) fn search(&self, q: &[f32], k: usize, l: usize) -> (Vec<u32>, usize) {
        let mut list: Vec<(f32, u32, bool)> =
            vec![(self.sq_dist(q, self.entry), self.entry, false)];
        let mut visited: HashSet<u32> = HashSet::from([self.entry]);
        let mut exact: Vec<(f32, u32)> = vec![];
        let mut expansions = 0;
        while let Some(pos) = list.iter().position(|e| !e.2) {
            let (_, id, _) = list[pos];
            list[pos].2 = true;
            let off = (id as usize / self.per_block) * BLOCK
                + (id as usize % self.per_block) * self.rec_bytes;
            let rec = self.dev.read(off, self.rec_bytes);
            expansions += 1;
            let deg = u32::from_le_bytes(rec[..4].try_into().unwrap()) as usize;
            #[allow(clippy::chunks_exact_to_as_chunks)]
            // decode the stored bytes the way they were written
            let v: Vec<f32> = rec[4 + 4 * R..]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            exact.push((l2(q, &v), id));
            for j in 0..deg {
                let nb = u32::from_le_bytes(rec[4 + 4 * j..8 + 4 * j].try_into().unwrap());
                if visited.insert(nb) {
                    list.push((self.sq_dist(q, nb), nb, false));
                }
            }
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            list.truncate(l);
        }
        exact.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        (exact.into_iter().take(k).map(|p| p.1).collect(), expansions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;
    use crate::data::{anisotropic, exact_topk};
    use crate::recall;

    #[test]
    fn every_expansion_is_one_block_read_and_a_long_list_finds_the_neighbours() {
        let data = anisotropic(1500, 16, 4, &mut Rng::new(3));
        let g = Graph::build(&data, 12, 80);
        assert!(g.nbrs.iter().all(|l| l.len() <= R));
        let dg = DiskGraph::build(&data, &g);
        let q = data.row(42);
        dg.dev.reset();
        let (got, expansions) = dg.search(q, 10, 80);
        assert_eq!(dg.dev.blocks_read.get() as usize, expansions);
        assert_eq!(dg.dev.requests.get() as usize, expansions);
        assert!(recall(&got, &exact_topk(q, &data, 10)) >= 0.9);
    }
}
