//! Seeded graph generators.

use crate::graph::{Edge, V};

pub struct Rng(pub u64);
impl Rng {
    pub fn step(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.step() % n.max(1)
    }
}

/// Uniform random directed multigraph with `m` edges, `types` relationship types and weights 1 to 20. Self-loops and parallel
/// edges can occur, on purpose.
pub fn random(n: usize, m: usize, types: u8, seed: u64) -> Vec<Edge> {
    let mut r = Rng(seed | 1);
    (0..m)
        .map(|_| Edge {
            src: r.below(n as u64) as V,
            dst: r.below(n as u64) as V,
            ty: r.below(types as u64) as u8,
            w: 1 + r.below(20) as u32,
        })
        .collect()
}

/// Preferential attachment: each new vertex links to `k` earlier ones chosen in proportion to their degree (by picking a random
/// endpoint of an existing edge). The degree distribution has a long tail: a few hubs and many small vertices, like a social network.
pub fn preferential(n: usize, k: usize, types: u8, seed: u64) -> Vec<Edge> {
    let mut r = Rng(seed | 1);
    let mut ends: Vec<V> = vec![0, 1];
    let mut edges = vec![Edge { src: 0, dst: 1, ty: 0, w: 1 }];
    for v in 2..n as V {
        for _ in 0..k.min(v as usize) {
            let u = ends[r.below(ends.len() as u64) as usize];
            edges.push(Edge { src: v, dst: u, ty: r.below(types as u64) as u8, w: 1 + r.below(20) as u32 });
            ends.push(u);
            ends.push(v);
        }
    }
    edges
}

/// The classic bad case for a binary join plan: one hub joined to `k` leaves, the leaves paired up. The hub is placed in the middle of
/// the id range. There are k(k-1)/2 two-edge paths through the hub and only k/2 triangles.
pub fn hub(k: usize) -> (usize, Vec<Edge>) {
    let n = k + 1;
    let hub = (k / 2) as V;
    let leaves: Vec<V> = (0..n as V).filter(|&v| v != hub).collect();
    let mut e = vec![];
    for &l in &leaves {
        e.push(Edge { src: hub, dst: l, ty: 0, w: 1 });
    }
    for p in leaves.chunks(2).filter(|p| p.len() == 2) {
        e.push(Edge { src: p[0], dst: p[1], ty: 0, w: 1 });
    }
    (n, e)
}
