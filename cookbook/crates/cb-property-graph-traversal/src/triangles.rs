//! The triangle query: three vertices, all three edges. The smallest query whose best plan is not a tree of binary joins.

use crate::graph::{Edge, V};

/// A simple undirected graph: no self-loops, no parallel edges, each neighbour list sorted.
pub struct Adj {
    pub off: Vec<usize>,
    pub nbr: Vec<V>,
}

impl Adj {
    pub fn from_edges(n: usize, edges: &[Edge]) -> Adj {
        let mut pairs: Vec<(V, V)> = edges.iter().filter(|e| e.src != e.dst).flat_map(|e| [(e.src, e.dst), (e.dst, e.src)]).collect();
        pairs.sort_unstable();
        pairs.dedup();
        let mut off = vec![0usize; n + 1];
        for p in &pairs {
            off[p.0 as usize + 1] += 1;
        }
        for i in 0..n {
            off[i + 1] += off[i];
        }
        Adj { off, nbr: pairs.iter().map(|p| p.1).collect() }
    }
    pub fn n(&self) -> usize {
        self.off.len() - 1
    }
    pub fn neighbors(&self, v: V) -> &[V] {
        &self.nbr[self.off[v as usize]..self.off[v as usize + 1]]
    }
    pub fn has_edge(&self, a: V, b: V) -> bool {
        self.neighbors(a).binary_search(&b).is_ok()
    }
    /// The neighbours greater than `v`. Counting each triangle once as a < b < c means only these are ever needed.
    pub fn higher(&self, v: V) -> &[V] {
        let s = self.neighbors(v);
        &s[s.partition_point(|&x| x <= v)..]
    }
    /// Renumber vertices by (degree, id) ascending, so that hubs get the highest ids and `higher` is short for them.
    pub fn by_degree(&self) -> Adj {
        let n = self.n();
        let mut order: Vec<V> = (0..n as V).collect();
        order.sort_by_key(|&v| (self.neighbors(v).len(), v));
        let mut rank = vec![0 as V; n];
        for (r, &v) in order.iter().enumerate() {
            rank[v as usize] = r as V;
        }
        let edges: Vec<Edge> = (0..n as V)
            .flat_map(|v| self.neighbors(v).iter().map(move |&w| (v, w)))
            .map(|(v, w)| Edge { src: rank[v as usize], dst: rank[w as usize], ty: 0, w: 1 })
            .collect();
        Adj::from_edges(n, &edges)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TriStats {
    pub triangles: u64,
    /// Rows a plan has to produce before it knows whether they are triangles.
    pub intermediate: u64,
    /// Element comparisons made by intersections or edge probes.
    pub comparisons: u64,
}

/// Every a < b < c with all three edges, found the slow obvious way. The reference for the tests.
pub fn triangles_brute(adj: &Adj) -> u64 {
    let n = adj.n() as V;
    let mut t = 0;
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                if adj.has_edge(a, b) && adj.has_edge(b, c) && adj.has_edge(a, c) {
                    t += 1;
                }
            }
        }
    }
    t
}

/// The plan a relational engine picks: join R(a,b) with S(b,c) first, producing every path a-b-c with a < b < c, then join the
/// result with T(a,c) as a filter. The first join's output is the intermediate result.
pub fn triangles_binary_join(adj: &Adj) -> TriStats {
    let mut st = TriStats::default();
    for b in 0..adj.n() as V {
        let nb = adj.neighbors(b);
        let split = nb.partition_point(|&x| x < b);
        let (lower, upper) = (&nb[..split], adj.higher(b));
        for &a in lower {
            for &c in upper {
                st.intermediate += 1;
                st.comparisons += (adj.neighbors(a).len().max(2) as f64).log2().ceil() as u64;
                if adj.has_edge(a, c) {
                    st.triangles += 1;
                }
            }
        }
    }
    st
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intersect {
    /// Two cursors advancing together: cost about |A| + |B|.
    Merge,
    /// Walk the shorter list and jump through the longer one by doubling steps then binary search: about |A| log |B|.
    Gallop,
    /// Gallop when one list is much longer than the other, merge otherwise.
    Adaptive,
}

pub fn intersect_count(a: &[V], b: &[V], mode: Intersect, cmp: &mut u64) -> u64 {
    let (s, l) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let gallop = match mode {
        Intersect::Merge => false,
        Intersect::Gallop => true,
        Intersect::Adaptive => l.len() > 16 * s.len().max(1),
    };
    let mut n = 0;
    if !gallop {
        let (mut i, mut j) = (0, 0);
        while i < s.len() && j < l.len() {
            *cmp += 1;
            match s[i].cmp(&l[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    n += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
    } else {
        let mut lo = 0;
        for &x in s {
            // double the step until it passes x, then binary search inside the last step
            let mut step = 1;
            while lo + step < l.len() && l[lo + step] < x {
                *cmp += 1;
                step *= 2;
            }
            let hi = (lo + step + 1).min(l.len());
            let found = l[lo..hi].partition_point(|&y| y < x);
            *cmp += (hi - lo).max(2).ilog2() as u64;
            lo += found;
            if lo < l.len() && l[lo] == x {
                n += 1;
                lo += 1;
            }
            if lo >= l.len() {
                break;
            }
        }
    }
    n
}

/// A worst-case-optimal plan (generic join): bind a, then b among a's higher neighbours, then c as the intersection of the higher
/// neighbours of a and of b. No list of two-edge paths is ever built; the only output is the count.
pub fn triangles_wcoj(adj: &Adj, mode: Intersect) -> TriStats {
    let mut st = TriStats::default();
    for a in 0..adj.n() as V {
        let ha = adj.higher(a);
        for &b in ha {
            st.triangles += intersect_count(ha, adj.higher(b), mode, &mut st.comparisons);
        }
    }
    st
}
