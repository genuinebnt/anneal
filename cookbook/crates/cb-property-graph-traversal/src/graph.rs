//! Compressed sparse row storage for a directed, typed, weighted multigraph.

use std::ops::Range;

pub type V = u32;
pub const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub src: V,
    pub dst: V,
    /// Relationship type, for example KNOWS or LIKES.
    pub ty: u8,
    pub w: u32,
}

/// Adjacency of every vertex in three parallel arrays. The edges of vertex `v` are positions `off[v]..off[v+1]`, sorted by
/// (type, destination, weight). The position of an edge is also its identity, which `paths.rs` uses for trail semantics.
#[derive(Clone, Default)]
pub struct Csr {
    pub off: Vec<usize>,
    pub dst: Vec<V>,
    pub ty: Vec<u8>,
    pub w: Vec<u32>,
}

impl Csr {
    pub fn build(n: usize, mut edges: Vec<Edge>) -> Csr {
        edges.sort_unstable_by_key(|e| (e.src, e.ty, e.dst, e.w));
        let mut off = vec![0usize; n + 1];
        for e in &edges {
            off[e.src as usize + 1] += 1;
        }
        for i in 0..n {
            off[i + 1] += off[i];
        }
        Csr {
            off,
            dst: edges.iter().map(|e| e.dst).collect(),
            ty: edges.iter().map(|e| e.ty).collect(),
            w: edges.iter().map(|e| e.w).collect(),
        }
    }

    pub fn n(&self) -> usize {
        self.off.len().saturating_sub(1)
    }
    pub fn edges(&self) -> usize {
        self.dst.len()
    }
    pub fn range(&self, v: V) -> Range<usize> {
        self.off[v as usize]..self.off[v as usize + 1]
    }
    pub fn degree(&self, v: V) -> usize {
        self.range(v).len()
    }
    pub fn neighbors(&self, v: V) -> &[V] {
        &self.dst[self.range(v)]
    }

    /// The edges of one relationship type: two binary searches over the vertex's own slice, no scan of the other types.
    pub fn typed_range(&self, v: V, ty: u8) -> Range<usize> {
        let r = self.range(v);
        let s = &self.ty[r.clone()];
        let lo = s.partition_point(|&t| t < ty);
        let hi = s.partition_point(|&t| t <= ty);
        r.start + lo..r.start + hi
    }
}

pub struct Graph {
    pub n: usize,
    pub label: Vec<u8>,
    pub out: Csr,
    pub inn: Csr,
}

impl Graph {
    /// Build both directions. Reverse edges keep their type and weight.
    pub fn build(n: usize, label: Vec<u8>, edges: &[Edge]) -> Graph {
        assert_eq!(label.len(), n);
        let rev: Vec<Edge> = edges.iter().map(|e| Edge { src: e.dst, dst: e.src, ..*e }).collect();
        Graph { n, label, out: Csr::build(n, edges.to_vec()), inn: Csr::build(n, rev) }
    }

    /// An undirected graph is stored as both directions of every edge.
    pub fn undirected(n: usize, label: Vec<u8>, edges: &[Edge]) -> Graph {
        let mut all = edges.to_vec();
        all.extend(edges.iter().map(|e| Edge { src: e.dst, dst: e.src, ..*e }));
        Graph::build(n, label, &all)
    }
}
