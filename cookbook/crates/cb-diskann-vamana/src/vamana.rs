//! The Vamana graph of DiskANN.
//!
//! A directed graph with out-degree at most `r`. A query walks it greedily from one fixed entry node: repeatedly expand the closest
//! unexpanded node in a list of the best `l` seen so far, until every node in the list has been expanded.
//!
//! What makes a good search graph is that from *any* node a greedy walk toward a target gets there in few steps. `robust_prune` builds that
//! property: it keeps, for each node, edges that point in different directions and, with `alpha > 1`, some long edges that skip over
//! several short ones.
use crate::data::Mat;
use crate::{Rng, l2};

pub struct Graph {
    pub nbrs: Vec<Vec<u32>>,
    pub medoid: u32,
    pub r: usize,
}

/// What a search did: the nodes it expanded in order (`visited`, with their distances to the query), and its final list.
pub struct SearchTrace {
    pub list: Vec<(f32, u32)>,
    pub visited: Vec<(f32, u32)>,
}

/// The node closest to the centroid of the data: the entry point that every search starts from.
pub fn medoid(data: &Mat) -> u32 {
    let mut mean = vec![0.0f32; data.dim];
    for i in 0..data.n {
        for (m, x) in mean.iter_mut().zip(data.row(i)) {
            *m += x / data.n as f32;
        }
    }
    (0..data.n).min_by(|&a, &b| l2(&mean, data.row(a)).total_cmp(&l2(&mean, data.row(b)))).unwrap() as u32
}

/// RobustPrune: choose at most `r` out-neighbours for `p` from `cands` (pairs of distance-to-p and id; `p` itself ignored).
///
/// Take the candidate nearest to `p`, keep it, and then discard every remaining candidate `v` that the kept node `p*` is *alpha-times closer to
/// than p is*: `alpha * d(p*, v) <= d(p, v)`. Such a `v` can be reached through `p*`, so a direct edge to it adds little. Repeat until `r` edges are kept or no candidate is left.
///
/// Distances here are *squared* Euclidean, so the rule compares `alpha^2 * d(p*, v)` with `d(p, v)`.
pub fn robust_prune(data: &Mat, p: u32, cands: &[(f32, u32)], alpha: f32, r: usize) -> Vec<u32> {
    let mut v: Vec<(f32, u32)> = cands.iter().filter(|c| c.1 != p).copied().collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v.dedup_by_key(|c| c.1);
    let a2 = alpha * alpha;
    let mut out = Vec::new();
    while !v.is_empty() {
        let (_, star) = v.remove(0);
        out.push(star);
        if out.len() == r {
            break;
        }
        v.retain(|&(dpv, id)| a2 * l2(data.row(star as usize), data.row(id as usize)) > dpv);
    }
    out
}

impl Graph {
    /// Greedy search from `start` for the `l` best nodes. `dist` gives the distance from the query to a node (exact here; the disk index uses an approximation).
    pub fn search(&self, start: u32, l: usize, dist: &dyn Fn(u32) -> f32) -> SearchTrace {
        let mut list: Vec<(f32, u32, bool)> = vec![(dist(start), start, false)];
        let mut seen = std::collections::HashSet::new();
        seen.insert(start);
        let mut visited = Vec::new();
        while let Some(at) = list.iter().position(|e| !e.2) {
            list[at].2 = true;
            let (d, id, _) = list[at];
            visited.push((d, id));
            for &n in &self.nbrs[id as usize] {
                if seen.insert(n) {
                    let dn = dist(n);
                    // insert in order, keeping the best l
                    let pos = list.partition_point(|e| e.0 < dn);
                    if pos < l {
                        list.insert(pos, (dn, n, false));
                        list.truncate(l);
                    }
                }
            }
        }
        SearchTrace { list: list.into_iter().map(|e| (e.0, e.1)).collect(), visited }
    }

    /// Build the graph over `data`: a random `r`-regular-ish start, then two passes of "search for each point from the medoid, prune the visited set
    /// into its out-edges, add the reverse edges, and prune any neighbour that overflowed". The first pass uses `alpha = 1`, the second `alpha`.
    pub fn build(data: &Mat, r: usize, l: usize, alpha: f32, seed: u64) -> Graph {
        let n = data.n;
        let mut rng = Rng(seed ^ 0xBEEF);
        let mut nbrs: Vec<Vec<u32>> = (0..n)
            .map(|i| {
                let mut v = Vec::new();
                while v.len() < r.min(n - 1) {
                    let c = rng.below(n) as u32;
                    if c as usize != i && !v.contains(&c) {
                        v.push(c);
                    }
                }
                v
            })
            .collect();
        let mut g = Graph { nbrs: std::mem::take(&mut nbrs), medoid: medoid(data), r };
        for pass_alpha in [1.0, alpha] {
            let mut order: Vec<u32> = (0..n as u32).collect();
            for i in (1..n).rev() {
                order.swap(i, rng.below(i + 1));
            }
            for p in order {
                let q = data.row(p as usize);
                let trace = g.search(g.medoid, l, &|x| l2(q, data.row(x as usize)));
                // candidates: everything the search expanded, plus the current out-neighbours
                let mut cands = trace.visited;
                cands.extend(g.nbrs[p as usize].iter().map(|&x| (l2(q, data.row(x as usize)), x)));
                let out = robust_prune(data, p, &cands, pass_alpha, r);
                g.nbrs[p as usize] = out.clone();
                for j in out {
                    if !g.nbrs[j as usize].contains(&p) {
                        g.nbrs[j as usize].push(p);
                        if g.nbrs[j as usize].len() > r {
                            let c: Vec<(f32, u32)> = g.nbrs[j as usize].iter().map(|&x| (l2(data.row(j as usize), data.row(x as usize)), x)).collect();
                            g.nbrs[j as usize] = robust_prune(data, j, &c, pass_alpha, r);
                        }
                    }
                }
            }
        }
        g
    }

    /// The baseline: each node linked to its `r` exact nearest neighbours. Accurate locally, with no long edges, so a search that starts far away can get stuck in the
    /// wrong cluster.
    pub fn knn(data: &Mat, r: usize) -> Graph {
        let nbrs: Vec<Vec<u32>> = (0..data.n)
            .map(|i| {
                let mut d: Vec<(f32, u32)> = (0..data.n).filter(|&j| j != i).map(|j| (l2(data.row(i), data.row(j)), j as u32)).collect();
                d.select_nth_unstable_by(r - 1, |a, b| a.0.total_cmp(&b.0));
                d.truncate(r);
                d.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                d.into_iter().map(|x| x.1).collect()
            })
            .collect();
        Graph { nbrs, medoid: medoid(data), r }
    }

    pub fn avg_degree(&self) -> f64 {
        self.nbrs.iter().map(|v| v.len()).sum::<usize>() as f64 / self.nbrs.len() as f64
    }

    /// How many nodes can be reached from the entry point by following edges.
    pub fn reachable(&self) -> usize {
        let mut seen = vec![false; self.nbrs.len()];
        let mut stack = vec![self.medoid];
        seen[self.medoid as usize] = true;
        let mut n = 1;
        while let Some(x) = stack.pop() {
            for &y in &self.nbrs[x as usize] {
                if !seen[y as usize] {
                    seen[y as usize] = true;
                    n += 1;
                    stack.push(y);
                }
            }
        }
        n
    }
}
