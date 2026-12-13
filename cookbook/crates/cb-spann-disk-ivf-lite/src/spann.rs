//! SPANN-lite: balanced k-means picks the centroids kept in RAM, the posting lists go on the device (packed or
//! page-aligned), boundary vectors are replicated by the closure and RNG rules, and a query probes lists while they are
//! almost as close as the nearest one.

use std::collections::HashSet;

use crate::data::Mat;
use crate::device::{BLOCK, Device, model_blocks};
use crate::{Rng, l2};

pub(crate) fn balanced_kmeans(
    data: &Mat,
    k: usize,
    cap: usize,
    iters: usize,
    rng: &mut Rng,
) -> (Vec<f32>, Vec<usize>) {
    let dim = data.dim;
    let mut cents: Vec<f32> = (0..k)
        .flat_map(|_| data.row(rng.below(data.n)).to_vec())
        .collect();
    let mut assign = vec![0usize; data.n];
    for _ in 0..iters {
        // each point's centroid preference order; points with the clearest preference choose first
        #[allow(clippy::type_complexity)]
        // (nearest distance, point, every centroid by distance), sorted once
        let mut order: Vec<(f32, usize, Vec<(f32, usize)>)> = (0..data.n)
            .map(|i| {
                let mut ds: Vec<(f32, usize)> = (0..k)
                    .map(|c| (l2(data.row(i), &cents[c * dim..(c + 1) * dim]), c))
                    .collect();
                ds.sort_by(|a, b| a.0.total_cmp(&b.0));
                (ds[0].0, i, ds)
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut load = vec![0usize; k];
        for (_, i, ds) in &order {
            let c = ds.iter().find(|(_, c)| load[*c] < cap).unwrap().1;
            load[c] += 1;
            assign[*i] = c;
        }
        let mut sums = vec![0.0f32; k * dim];
        for i in 0..data.n {
            for d in 0..dim {
                sums[assign[i] * dim + d] += data.row(i)[d];
            }
        }
        for c in 0..k {
            if load[c] > 0 {
                for d in 0..dim {
                    cents[c * dim + d] = sums[c * dim + d] / load[c] as f32;
                }
            } else {
                cents[c * dim..(c + 1) * dim].copy_from_slice(data.row(rng.below(data.n)));
            }
        }
    }
    (cents, assign)
}

// ---------- SPANN-lite ----------

const ENTRY_BYTES_PER_DIM: usize = 4;
/// Closure slack: a centroid within (1+eps) of the nearest one is a replica candidate. In high dimensions distances
/// concentrate (d_2/d_1 is close to 1), so useful eps values are larger than intuition from 2-D pictures suggests.
pub(crate) const REPL_EPS: f32 = 0.25;
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Layout {
    Packed,
    Aligned,
}
pub(crate) struct Spann {
    dim: usize,
    k: usize,
    cents: Vec<f32>,
    pub(crate) dir: Vec<(usize, usize)>, // (byte offset, entries) per posting list
    pub(crate) dev: Device,
    entry_bytes: usize,
    pub(crate) replicas_total: usize,
    pub(crate) max_replicas: usize,
}
pub(crate) struct QueryStats {
    pub(crate) postings: usize,
    scanned: usize,
}

impl Spann {
    fn centroid(&self, c: usize) -> &[f32] {
        &self.cents[c * self.dim..(c + 1) * self.dim]
    }
    /// `eps_closure` = 0 or r_max = 1 disables replication.
    pub(crate) fn build(
        data: &Mat,
        cents: &[f32],
        k: usize,
        eps_closure: f32,
        r_max: usize,
        layout: Layout,
    ) -> (Spann, Vec<Vec<usize>>) {
        let dim = data.dim;
        let mut lists: Vec<Vec<u32>> = vec![vec![]; k];
        let mut chosen_all = Vec::with_capacity(data.n);
        let cc = |a: usize, b: usize| {
            l2(
                &cents[a * dim..(a + 1) * dim],
                &cents[b * dim..(b + 1) * dim],
            )
        };
        for i in 0..data.n {
            let mut ds: Vec<(f32, usize)> = (0..k)
                .map(|c| (l2(data.row(i), &cents[c * dim..(c + 1) * dim]), c))
                .collect();
            ds.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut chosen: Vec<usize> = vec![ds[0].1];
            for &(d, c) in ds.iter().skip(1).take(15) {
                if chosen.len() >= r_max {
                    break;
                }
                let close_enough = d.sqrt() <= (1.0 + eps_closure) * ds[0].0.sqrt(); // closure: almost as near as the nearest
                let rng_ok = chosen.iter().all(|&s| cc(c, s) >= d); // RNG: not "behind" an already chosen centroid
                if close_enough && rng_ok {
                    chosen.push(c);
                }
            }
            for &c in &chosen {
                lists[c].push(i as u32);
            }
            chosen_all.push(chosen);
        }
        let entry_bytes = 4 + dim * ENTRY_BYTES_PER_DIM;
        let (mut bytes, mut dir) = (Vec::new(), Vec::with_capacity(k));
        for l in &lists {
            if layout == Layout::Aligned {
                bytes.resize(bytes.len().div_ceil(BLOCK) * BLOCK, 0); // pad so every list starts on a block boundary
            }
            dir.push((bytes.len(), l.len()));
            for &id in l {
                bytes.extend_from_slice(&id.to_le_bytes());
                for x in data.row(id as usize) {
                    bytes.extend_from_slice(&x.to_le_bytes());
                }
            }
        }
        let replicas_total = lists.iter().map(|l| l.len()).sum();
        let max_replicas = chosen_all.iter().map(|c| c.len()).max().unwrap();
        (
            Spann {
                dim,
                k,
                cents: cents.to_vec(),
                dir,
                dev: Device::new(bytes),
                entry_bytes,
                replicas_total,
                max_replicas,
            },
            chosen_all,
        )
    }
    /// Probe centroids nearest-first while rank < nprobe and d_i <= (1+eps_q) d_1; read each list with one request.
    pub(crate) fn search(
        &self,
        q: &[f32],
        k: usize,
        nprobe: usize,
        eps_q: f32,
    ) -> (Vec<u32>, QueryStats) {
        let mut cd: Vec<(f32, usize)> = (0..self.k).map(|c| (l2(q, self.centroid(c)), c)).collect();
        cd.sort_by(|a, b| a.0.total_cmp(&b.0));
        let d1 = cd[0].0.sqrt();
        let (mut seen, mut cand, mut st) = (
            HashSet::new(),
            Vec::new(),
            QueryStats {
                postings: 0,
                scanned: 0,
            },
        );
        for (rank, &(d, c)) in cd.iter().enumerate() {
            if rank >= nprobe || d.sqrt() > (1.0 + eps_q) * d1 {
                break;
            }
            let (off, cnt) = self.dir[c];
            let buf = self.dev.read(off, cnt * self.entry_bytes);
            st.postings += 1;
            for e in buf.chunks_exact(self.entry_bytes) {
                let id = u32::from_le_bytes(e[..4].try_into().unwrap());
                st.scanned += 1;
                if !seen.insert(id) {
                    continue; // replica already scored via another list
                }
                #[allow(clippy::chunks_exact_to_as_chunks)]
                // decode the stored bytes the way they were written
                let v: Vec<f32> = e[4..]
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                    .collect();
                cand.push((l2(q, &v), id));
            }
        }
        cand.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        (cand.into_iter().take(k).map(|p| p.1).collect(), st)
    }
    /// Blocks the layout model says a probe of these centroids must read.
    pub(crate) fn model_probe_blocks(&self, q: &[f32], nprobe: usize, eps_q: f32) -> u64 {
        let mut cd: Vec<(f32, usize)> = (0..self.k).map(|c| (l2(q, self.centroid(c)), c)).collect();
        cd.sort_by(|a, b| a.0.total_cmp(&b.0));
        let d1 = cd[0].0.sqrt();
        cd.iter()
            .enumerate()
            .take_while(|(r, (d, _))| *r < nprobe && d.sqrt() <= (1.0 + eps_q) * d1)
            .map(|(_, (_, c))| model_blocks(self.dir[*c].0, self.dir[*c].1 * self.entry_bytes))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{clusters, exact_topk};
    use crate::recall;

    fn small() -> (Mat, Vec<f32>, usize) {
        let mut rng = Rng::new(5);
        let data = clusters(800, 8, 6, 2.0, 0.8, &mut rng);
        let k = 12;
        let (cents, _) = balanced_kmeans(
            &data,
            k,
            (1.25 * 800.0 / k as f64).ceil() as usize,
            4,
            &mut rng,
        );
        (data, cents, k)
    }

    #[test]
    fn balanced_kmeans_respects_its_capacity() {
        let mut rng = Rng::new(9);
        let data = clusters(600, 8, 3, 3.0, 0.3, &mut rng); // three blobs, but ten lists with room for 63 each
        let (_, assign) = balanced_kmeans(&data, 10, 63, 4, &mut rng);
        let mut load = [0usize; 10];
        for a in assign {
            load[a] += 1;
        }
        assert!(load.iter().all(|&l| l <= 63), "{load:?}");
    }

    #[test]
    fn probing_every_list_without_pruning_is_exact() {
        let (data, cents, k) = small();
        let (sp, _) = Spann::build(&data, &cents, k, 0.0, 1, Layout::Packed);
        for i in (0..data.n).step_by(97) {
            let (got, st) = sp.search(data.row(i), 10, k, 1e9);
            assert_eq!(st.postings, k);
            assert_eq!(recall(&got, &exact_topk(data.row(i), &data, 10)), 1.0);
        }
    }

    #[test]
    fn aligned_lists_start_on_block_boundaries_and_replicas_only_add_entries() {
        let (data, cents, k) = small();
        let (plain, _) = Spann::build(&data, &cents, k, 0.0, 1, Layout::Aligned);
        let (repl, chosen) = Spann::build(&data, &cents, k, REPL_EPS, 8, Layout::Aligned);
        assert!(repl.dir.iter().all(|&(off, _)| off % BLOCK == 0));
        assert_eq!(
            plain.replicas_total, data.n,
            "without replication every vector is stored once"
        );
        assert!(repl.replicas_total >= data.n);
        assert!(chosen.iter().all(|c| !c.is_empty() && c.len() <= 8));
    }
}
