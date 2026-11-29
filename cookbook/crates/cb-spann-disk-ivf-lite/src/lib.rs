//! RECIPE 874 (vectors): SPANN-style disk-resident ANN: centroids in RAM, posting lists on a simulated SSD, boundary replication, query-aware pruning, I/O accounting vs a DiskANN-style graph.
//! LEVEL: advanced
//! Use in: billion-scale vector search where the vectors do not fit in RAM and the SSD is the bottleneck: count BLOCK READS, not distance computations.   Run: cargo run --release -p cb-spann-disk-ivf-lite
//!
//! THE COST MODEL: on an SSD one random 4 KiB read costs ~80-100 us at queue depth 1, and the next sequential blocks of the same request cost ~5-10 us each.
//! So an index is judged by (a) how many requests ("seeks") a query issues and (b) how many blocks they cover, at a given recall. The simulated
//! `Device` counts both, and we print a modelled latency (80 us per seek + 8 us per block; a model, not a measurement).
//! SPANN (Chen et al., NeurIPS 2021) design, reproduced in miniature:
//!   * HEAD in memory: ~n/100 centroids from BALANCED k-means (capacity cap = 1.25 n/k, because a huge posting list is a latency outlier).
//!     CAVEAT of this miniature: the cap bounds the k-means assignment only. The lists are then rebuilt by nearest-centroid + closure assignment,
//!     which can exceed it (the run prints the largest list). A production system has to split oversized postings (see SPFresh).
//!   * POSTING LISTS on disk: all vectors assigned to a centroid, stored contiguously: ONE seek reads a whole list.
//!   * BOUNDARY REPLICATION ("closure assignment" + RNG pruning): a vector near the boundary of two cells is stored in BOTH lists so a query that
//!     lands on the "wrong" side still finds it. Replica rule for vector x with sorted centroid distances d_1 <= d_2 <= ...: take c_j only if
//!     d_j <= (1+eps) d_1 (it is almost as close as the nearest) AND for every already chosen c_s, d(c_j, c_s) >= d(x, c_j) (RNG rule: if c_j is
//!     closer to a chosen centroid than to x, it lies "behind" it and adds no new direction). At most `R_MAX` replicas. Costs disk space, saves I/O per query.
//!   * QUERY-AWARE DYNAMIC PRUNING: probe centroid i only while d_i(q) <= (1+eps_q) d_1(q) (up to `nprobe`): easy queries (one clear cell) read
//!     one list, ambiguous queries read several. It is a HEURISTIC and its value depends on the data (see below).
//!   * PAGE-ALIGNED LAYOUT: each list starts on a 4 KiB boundary, so a list of L bytes costs ceil(L/4096) blocks instead of up to one more when packed.
//! DISKANN-STYLE BASELINE: graph (R=24 links) + in-RAM SQ8 copy of vectors for navigation; each node's record [degree, links, full vector] lives in its
//! own slot (17 per block); expanding a node = one block read; the answer is re-ranked with the full vectors read along the way.
//!
//! VERIFIED: (1) with nothing pruned and every list probed, recall is exactly 1.0 (every vector is in >= 1 list); (2) the block reads the device
//! counted equal the layout model, for packed and aligned layouts, for every query; aligned never reads more blocks than packed; (3) balanced
//! k-means respects its capacity; sampled replica sets obey the closure and RNG rules; (4) at a FIXED nprobe, replication (same centroids) never
//! lowers recall (replicated lists are supersets) and raises recall@10 at nprobe=1 by more than 0.1 on low-intrinsic-dimension data;
//! (5) AT EQUAL MEAN BLOCKS READ, dynamic pruning has higher recall than fixed nprobe on clustered and low-intrinsic-dimension data (eps_q 0.05
//! and 0.10) and LOWER recall on near-isotropic data (eps_q 0.10); (6) both indexes reach recall 0.95.
//! HOW TO COMPARE PRUNING HONESTLY: "pruned reads fewer blocks than nprobe=16" proves nothing, because it also has lower recall. Compare recall at
//! the SAME mean I/O. The fixed-nprobe curve between p and p+1 is linearly interpolated; that point is achievable (send a random fraction of
//! queries to p+1). WHERE IT FAILS: when the data is close to one isotropic blob, the ratio d_i(q)/d_1(q) says little about which queries need
//! more lists, and here the uneven budget does worse than giving every query the same number of lists. Measure on your own data before enabling it.
//! The gain where it does work is a few recall points in this miniature, not a multiple.
//! WHY REPLICATION BARELY FIRES ON ISOTROPIC DATA (read the x factor in the first table): centroids are averages of noisy points, so they tend to sit
//! closer to each other than a point sits to them, and the RNG rule then rejects the second centroid.
//! HONEST NOTE: the comparison I/O-per-recall depends on data, entry size and parameters; the graph here keeps SQ8 vectors in RAM (8 bits/dim; DiskANN uses ~32 byte PQ codes)
//! and counts every expansion as a read; SPANN keeps only centroids. Read the numbers as a demonstration of the accounting, not a benchmark verdict.
//! COMMON USES: SPANN (Microsoft SPTAG, Bing-scale), Pinecone/Turbopuffer-style object-storage IVF layouts (a posting list = one object range-GET), DiskANN/Vamana in
//! Azure and in Milvus, Lucene on SSD, Faiss IVF with on-disk inverted lists (`OnDiskInvertedLists`).
//! Read: SPANN: Highly-efficient Billion-scale Approximate Nearest Neighbor Search, Chen et al. https://arxiv.org/abs/2111.08566 ;
//! DiskANN: Fast Accurate Billion-point Nearest Neighbor Search on a Single Node, Subramanya et al. https://proceedings.neurips.cc/paper/2019/file/09853c7fb1d3f8ee67a61b6bf4a7f8e6-Paper.pdf ;
//! FreshDiskANN https://arxiv.org/abs/2105.09613 ; https://arxiv.org/abs/1603.09320 (HNSW).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: set `R_MAX` to 2, 4 and 8 in `Spann::build`. Plot posting-space amplification against recall at nprobe=3; where do returns diminish?
//!   - [S] Change `BLOCK` to 512 and to 16384. Which layout (packed or aligned) loses more, and does the SPANN-vs-graph block-count ordering flip?
//!   - [M] Replace the brute-force centroid scan in `Spann::search` with a small graph over centroids (reuse the `Graph` type here) and count the extra RAM-only distance computations.
//!   - [M] Real-world port: model an object store (S3-like) where a request costs 15 ms regardless of size up to 1 MiB; rewrite `Device::latency_us` and find the best posting size.
//!   - [A] PROJECT: store the posting entries as int8 codes (see `scalar_binary_quantization_rescoring`) plus a separate f32 file read only for the top `k*oversample`; measure blocks/query, and put the router in front of the segments of `vector_index_updates_persistence`.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: data (the three data shapes and the exact top-k), device (the simulated SSD that
// counts seeks and blocks), spann (balanced k-means for the head, posting lists, replication and pruning), and graph
// (the DiskANN-style baseline). The three experiments live in `checks/`.
mod data; // matrices of vectors: clustered, uniform, low-intrinsic-dimension; exact top-k
mod device; // the simulated block device and the layout model
mod graph; // the graph baseline: in-RAM SQ8 navigation, one block read per expanded node
mod spann; // SPANN-lite: centroids in RAM, posting lists on the device

pub mod checks;

use std::cmp::Ordering;

/// The seeded xorshift generator. The binary threads ONE generator through the three experiments, in order, so each
/// experiment's data depends on the ones before it.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    fn gauss(&mut self) -> f32 {
        let (u, v) = (self.unit(), self.unit());
        ((-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()) as f32
    }
}

fn l2(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

fn recall(a: &[u32], e: &[u32]) -> f64 {
    a.iter().filter(|x| e.contains(x)).count() as f64 / e.len() as f64
}

#[derive(PartialEq, Clone, Copy)]
struct F(f32);
impl Eq for F {}
impl PartialOrd for F {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for F {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}
