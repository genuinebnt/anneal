//! RECIPE 4119 (database): DiskANN in depth, the Vamana graph and the disk index built on it.
//! LEVEL: advanced
//! Use in: understanding how a billion vectors are searched with a few dozen gigabytes of RAM and an SSD: what Vamana's pruning rule does that
//! HNSW's and a k-nearest-neighbour graph's do not, why the compressed vectors live in RAM and the full ones on disk, and how beam width,
//! cache and layout trade I/O against latency.
//! Run: cargo run --release -p cb-diskann-vamana
//!
//! WHAT: the algorithms of the DiskANN paper, built from parts, in one process.
//! * `data.rs`: clustered vectors, queries, exact ground truth, recall.
//! * `vamana.rs`: `Graph`: greedy search, `robust_prune` (the alpha rule), the two-pass build from a random graph with the medoid as entry,
//!   and a k-nearest-neighbour graph builder for comparison.
//! * `pq.rs`: product quantization: k-means codebooks, codes, asymmetric distance tables.
//! * `disk.rs`: `DiskIndex`: one sector per few nodes holding vector and neighbour list, a RAM-resident code table, beam search with batched
//!   sector reads, exact re-ranking, a hot-node cache and two layouts, with `Stats` that count sector reads and round trips.
//!
//! The tests check the pruning rule on its definition, graph invariants, recall against brute force, the I/O accounting against the layout,
//! and that the cache never changes an answer.
//!
//! COMMON USES: Microsoft DiskANN and its Azure/Bing deployments, Vespa, Milvus and pgvector's DiskANN-style indexes, Pinecone-like
//! serverless indexes, FreshDiskANN (streaming updates), Filtered- and OOD-DiskANN; the in-memory Vamana is also used inside other indexes.
//! Read: Subramanya et al., "DiskANN: Fast Accurate Billion-point Nearest Neighbor Search on a Single Node" (NeurIPS 2019),
//! https://proceedings.neurips.cc/paper/2019/hash/09853c7fb1d3f8ee67a61b6bf4a7f8e6-Abstract.html and Jégou et al., "Product Quantization
//! for Nearest Neighbor Search" (TPAMI 2011)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod data;
pub mod disk;
pub mod pq;
pub mod vamana;

/// A small deterministic generator (xorshift) so every run and every test is reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    /// uniform in [0, 1)
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// standard normal, Box-Muller
    pub fn normal(&mut self) -> f32 {
        let (u1, u2) = (self.unit().max(1e-7), self.unit());
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos()
    }
}

/// Squared Euclidean distance.
#[inline]
pub fn l2(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}
