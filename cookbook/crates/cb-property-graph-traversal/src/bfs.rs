//! Breadth-first search three ways, shortest paths, and Dijkstra.

use crate::graph::{Csr, NONE, V};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BfsStats {
    /// Adjacency entries read. This is the cost the direction switch is meant to reduce.
    pub edges_examined: u64,
    /// Vertices looked at only to see whether they are unvisited (bottom-up levels scan every vertex).
    pub vertices_scanned: u64,
    pub levels: u32,
    pub bottom_up_levels: u32,
}

/// Distance in hops from `src`, `NONE` where unreachable. With `ty`, only edges of that relationship type are followed and only
/// they are read: the typed range of each vertex is found by binary search.
pub fn bfs_top_down(csr: &Csr, src: V, ty: Option<u8>) -> (Vec<u32>, BfsStats) {
    let n = csr.n();
    let mut dist = vec![NONE; n];
    let mut st = BfsStats::default();
    if n == 0 {
        return (dist, st);
    }
    dist[src as usize] = 0;
    let mut frontier = vec![src];
    while !frontier.is_empty() {
        let mut next = vec![];
        for &u in &frontier {
            let r = match ty {
                Some(t) => csr.typed_range(u, t),
                None => csr.range(u),
            };
            st.edges_examined += r.len() as u64;
            for &w in &csr.dst[r] {
                if dist[w as usize] == NONE {
                    dist[w as usize] = dist[u as usize] + 1;
                    next.push(w);
                }
            }
        }
        if !next.is_empty() {
            st.levels += 1;
        }
        frontier = next;
    }
    (dist, st)
}

fn out_degree_sum(csr: &Csr, vs: &[V]) -> u64 {
    vs.iter().map(|&v| csr.degree(v) as u64).sum()
}

/// Direction-optimising BFS (Beamer, Asanovic, Patterson). When the frontier holds a large share of the graph's remaining edges,
/// almost every neighbour it reaches is already visited, so searching from the other side is cheaper: each unvisited vertex looks
/// through its in-neighbours and stops at the first one that is in the frontier. It switches to bottom-up when
/// `frontier edges * alpha > unvisited edges` and back when `frontier size * beta < n`.
pub fn bfs_hybrid(out: &Csr, inn: &Csr, src: V, alpha: u64, beta: u64) -> (Vec<u32>, BfsStats) {
    let n = out.n();
    let mut dist = vec![NONE; n];
    let mut st = BfsStats::default();
    if n == 0 {
        return (dist, st);
    }
    dist[src as usize] = 0;
    let mut frontier = vec![src];
    let mut unvisited_edges = out.edges() as u64 - out.degree(src) as u64;
    let mut bottom_up = false;
    let mut level = 0u32;
    while !frontier.is_empty() {
        let m_f = out_degree_sum(out, &frontier);
        if !bottom_up && m_f * alpha > unvisited_edges {
            bottom_up = true;
        } else if bottom_up && (frontier.len() as u64) * beta < n as u64 {
            bottom_up = false;
        }
        level += 1;
        let mut next = vec![];
        if bottom_up {
            st.bottom_up_levels += 1;
            let mut in_frontier = vec![false; n];
            for &u in &frontier {
                in_frontier[u as usize] = true;
            }
            for v in 0..n {
                st.vertices_scanned += 1;
                if dist[v] != NONE {
                    continue;
                }
                for &u in inn.neighbors(v as V) {
                    st.edges_examined += 1;
                    if in_frontier[u as usize] {
                        dist[v] = level;
                        next.push(v as V);
                        break;
                    }
                }
            }
        } else {
            for &u in &frontier {
                st.edges_examined += out.degree(u) as u64;
                for &w in out.neighbors(u) {
                    if dist[w as usize] == NONE {
                        dist[w as usize] = level;
                        next.push(w);
                    }
                }
            }
        }
        if !next.is_empty() {
            st.levels += 1;
        }
        unvisited_edges = unvisited_edges.saturating_sub(out_degree_sum(out, &next));
        frontier = next;
    }
    (dist, st)
}

/// Shortest path by hops, searching from both ends and always expanding the side whose frontier has fewer outgoing edges.
/// Returns the path and the number of adjacency entries read.
pub fn shortest_path_bidir(out: &Csr, inn: &Csr, s: V, t: V) -> (Option<Vec<V>>, u64) {
    if s == t {
        return (Some(vec![s]), 0);
    }
    let n = out.n();
    let (mut df, mut db) = (vec![NONE; n], vec![NONE; n]);
    let (mut pf, mut pb) = (vec![NONE; n], vec![NONE; n]);
    df[s as usize] = 0;
    db[t as usize] = 0;
    let (mut ff, mut fb) = (vec![s], vec![t]);
    let mut examined = 0u64;
    while !ff.is_empty() && !fb.is_empty() {
        // the best meeting seen in this level: (total length, last vertex on the s side, first vertex on the t side)
        let mut best: Option<(u32, V, V)> = None;
        if out_degree_sum(out, &ff) <= out_degree_sum(inn, &fb) {
            let mut next = vec![];
            for &u in &ff {
                examined += out.degree(u) as u64;
                for &w in out.neighbors(u) {
                    if df[w as usize] == NONE {
                        df[w as usize] = df[u as usize] + 1;
                        pf[w as usize] = u;
                        next.push(w);
                    }
                    if db[w as usize] != NONE {
                        let len = df[u as usize] + 1 + db[w as usize];
                        if best.is_none_or(|b| len < b.0) {
                            best = Some((len, u, w));
                        }
                    }
                }
            }
            ff = next;
        } else {
            let mut next = vec![];
            for &u in &fb {
                examined += inn.degree(u) as u64;
                for &w in inn.neighbors(u) {
                    if db[w as usize] == NONE {
                        db[w as usize] = db[u as usize] + 1;
                        pb[w as usize] = u;
                        next.push(w);
                    }
                    if df[w as usize] != NONE {
                        let len = df[w as usize] + 1 + db[u as usize];
                        if best.is_none_or(|b| len < b.0) {
                            best = Some((len, w, u));
                        }
                    }
                }
            }
            fb = next;
        }
        if let Some((_, a, b)) = best {
            let mut path = vec![a];
            while *path.last().unwrap() != s {
                path.push(pf[*path.last().unwrap() as usize]);
            }
            path.reverse();
            path.push(b);
            while *path.last().unwrap() != t {
                path.push(pb[*path.last().unwrap() as usize]);
            }
            return (Some(path), examined);
        }
    }
    (None, examined)
}

/// Weighted shortest distances from `src` over the edge weights, `u64::MAX` where unreachable, with the parent of each vertex.
pub fn dijkstra(csr: &Csr, src: V) -> (Vec<u64>, Vec<V>) {
    let n = csr.n();
    let mut dist = vec![u64::MAX; n];
    let mut parent = vec![NONE; n];
    if n == 0 {
        return (dist, parent);
    }
    dist[src as usize] = 0;
    let mut heap = BinaryHeap::new();
    heap.push(Reverse((0u64, src)));
    while let Some(Reverse((d, u))) = heap.pop() {
        if d > dist[u as usize] {
            continue; // a stale entry: a shorter route to u was found after this was pushed
        }
        for e in csr.range(u) {
            let (w, nd) = (csr.dst[e], d + csr.w[e] as u64);
            if nd < dist[w as usize] {
                dist[w as usize] = nd;
                parent[w as usize] = u;
                heap.push(Reverse((nd, w)));
            }
        }
    }
    (dist, parent)
}
