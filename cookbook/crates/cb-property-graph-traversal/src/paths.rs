//! Variable-length path patterns and chain patterns.

use crate::graph::{Csr, Graph, V};

/// What `(a)-[*min..max]->(b)` means is a choice, and the three common answers differ by orders of magnitude in cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Semantics {
    /// Anything goes: vertices and edges may repeat. Counted by dynamic programming in time `max * edges`.
    Walk,
    /// No edge twice (Cypher's default for variable-length relationships). Vertices may repeat. Needs enumeration.
    Trail,
    /// No vertex twice, so also no edge twice. Needs enumeration, and finding the longest one is NP-hard.
    Simple,
}

/// The number of paths of length `min..=max` that start at `src` (length 0 is the empty path). With `ty`, only that type is followed.
pub fn count_paths(csr: &Csr, src: V, min: u32, max: u32, sem: Semantics, ty: Option<u8>) -> u64 {
    if csr.n() == 0 {
        return 0;
    }
    match sem {
        Semantics::Walk => {
            let n = csr.n();
            let mut cur = vec![0u64; n];
            cur[src as usize] = 1;
            let mut total = if min == 0 { 1 } else { 0 };
            for len in 1..=max {
                let mut next = vec![0u64; n];
                for v in 0..n {
                    if cur[v] == 0 {
                        continue;
                    }
                    let r = match ty {
                        Some(t) => csr.typed_range(v as V, t),
                        None => csr.range(v as V),
                    };
                    for &w in &csr.dst[r] {
                        next[w as usize] += cur[v];
                    }
                }
                if len >= min {
                    total += next.iter().sum::<u64>();
                }
                cur = next;
            }
            total
        }
        Semantics::Trail | Semantics::Simple => {
            let mut used_e = vec![false; csr.edges()];
            let mut used_v = vec![false; csr.n()];
            used_v[src as usize] = true;
            let mut count = 0;
            dfs(csr, src, 0, (min, max), ty, sem, &mut used_e, &mut used_v, &mut count);
            count
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dfs(csr: &Csr, u: V, depth: u32, (min, max): (u32, u32), ty: Option<u8>, sem: Semantics, ue: &mut [bool], uv: &mut [bool], count: &mut u64) {
    if depth >= min {
        *count += 1;
    }
    if depth == max {
        return;
    }
    let r = match ty {
        Some(t) => csr.typed_range(u, t),
        None => csr.range(u),
    };
    for e in r {
        let w = csr.dst[e];
        match sem {
            Semantics::Trail => {
                if ue[e] {
                    continue;
                }
                ue[e] = true;
                dfs(csr, w, depth + 1, (min, max), ty, sem, ue, uv, count);
                ue[e] = false;
            }
            _ => {
                if uv[w as usize] {
                    continue;
                }
                uv[w as usize] = true;
                dfs(csr, w, depth + 1, (min, max), ty, sem, ue, uv, count);
                uv[w as usize] = false;
            }
        }
    }
}

/// The distinct vertices reachable by a walk of length `min..=max`. This is a set, not a count of paths, and costs `max * edges`
/// whatever the number of paths is: when a query only needs the endpoints, the cheap semantics is available.
pub fn reachable_by_walk(csr: &Csr, src: V, min: u32, max: u32, ty: Option<u8>) -> Vec<V> {
    let n = csr.n();
    if n == 0 {
        return vec![];
    }
    let mut level = vec![false; n];
    level[src as usize] = true;
    let mut seen = vec![false; n];
    if min == 0 {
        seen[src as usize] = true;
    }
    for len in 1..=max {
        let mut next = vec![false; n];
        for v in (0..n).filter(|&v| level[v]) {
            let r = match ty {
                Some(t) => csr.typed_range(v as V, t),
                None => csr.range(v as V),
            };
            for &w in &csr.dst[r] {
                next[w as usize] = true;
            }
        }
        if len >= min {
            for v in 0..n {
                seen[v] |= next[v];
            }
        }
        level = next;
    }
    (0..n as V).filter(|&v| seen[v as usize]).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Out,
    In,
}

/// One hop of a chain pattern such as `(a)-[:KNOWS]->(b)<-[:LIKES]-(c)`.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub ty: Option<u8>,
    pub dir: Dir,
}

fn hop(g: &Graph, v: V, s: Step) -> &[V] {
    let csr = if s.dir == Dir::Out { &g.out } else { &g.inn };
    let r = match s.ty {
        Some(t) => csr.typed_range(v, t),
        None => csr.range(v),
    };
    &csr.dst[r]
}

/// Count the matches of a chain pattern by materialising every partial match as a row (one vertex id per row: only the end matters
/// for a count). Returns (matches, the most rows alive at once).
pub fn chain_flat(g: &Graph, start: &[V], steps: &[Step]) -> (u64, usize) {
    let mut rows = start.to_vec();
    let mut peak = rows.len();
    for &s in steps {
        let mut next = vec![];
        for &v in &rows {
            next.extend_from_slice(hop(g, v, s));
        }
        rows = next;
        peak = peak.max(rows.len());
    }
    (rows.len() as u64, peak)
}

/// The same count with one multiplicity per vertex instead of one row per partial match (Kuzu calls this factorisation). Returns
/// (matches, the most distinct vertices alive at once).
pub fn chain_factorized(g: &Graph, start: &[V], steps: &[Step]) -> (u64, usize) {
    let mut cnt = vec![0u64; g.n];
    for &v in start {
        cnt[v as usize] += 1;
    }
    let mut peak = cnt.iter().filter(|&&c| c > 0).count();
    for &s in steps {
        let mut next = vec![0u64; g.n];
        for v in 0..g.n {
            if cnt[v] > 0 {
                for &w in hop(g, v as V, s) {
                    next[w as usize] += cnt[v];
                }
            }
        }
        cnt = next;
        peak = peak.max(cnt.iter().filter(|&&c| c > 0).count());
    }
    (cnt.iter().sum(), peak)
}
