//! RECIPE 870 (vectors): distance kernels for vector search: scalar, multi-accumulator, autovectorised, AVX2/FMA and NEON, f16/bf16/i8 storage.
//! LEVEL: intermediate
//! Use in: the inner loop of every vector index (brute force, IVF, HNSW, PQ re-ranking); all of them spend 60-90% of their time here.   Run: cargo run --release -p cb-vector-distance-kernels-simd
//!
//! WHAT: the five kernels a vector database needs (squared L2, dot / inner product, cosine, Hamming over bit codes, and the
//! "negative inner product" distance) each written several ways, all checked against an f64 scalar ORACLE:
//!   1. `scalar`    one accumulator. The loop-carried dependency on `acc` caps it at one add per FP latency (~4 cycles).
//!   2. `unroll4`   four independent accumulators written by hand. Breaks the dependency chain, so the CPU overlaps adds.
//!   3. `chunked`   `chunks_exact(8)` with an `[f32; 8]` accumulator. LLVM turns the array into one SIMD register (no
//!                  `unsafe`, no intrinsics). Floats are not associative so LLVM will NOT reorder a plain `sum()`; writing the
//!                  lanes yourself is the permission slip.
//!   4. `avx2_fma`  x86_64 intrinsics (two 8-lane FMA accumulators), chosen at run time with `is_x86_feature_detected!`.
//!   5. `neon`      aarch64 intrinsics (four 4-lane FMA accumulators). NEON is baseline on aarch64 so no detection is needed.
//! Only variants that exist on the machine are built (cfg-gated); the scalar fallback always exists. On this machine you see
//! whichever of avx2/neon applies; the other branch is compiled out, so it is written to be obviously correct, not benchmarked here.
//!
//! STORAGE FORMATS (memory bandwidth, not FLOPs, is the real limit once vectors leave the cache):
//!   * f16 (IEEE half) and bf16 (top 16 bits of f32): hand-written converters, verified EXHAUSTIVELY over all 65536 f16 bit
//!     patterns and against a nearest-value oracle. Kernels widen to f32 per element and accumulate in f32.
//!   * i8 with a per-vector scale: integer dot with i32 accumulators is EXACT (no rounding at all), then multiply by the scales.
//! THE NORM TRICK: |a-b|^2 = |a|^2 + |b|^2 - 2 a.b. If norms are precomputed (stored next to each vector), one dot product
//! gives L2 and a matrix-matrix product (GEMM) gives all pairwise distances. The price is CANCELLATION when a is close to b
//! (the answer is tiny, the terms are big). We measure that error and clamp at 0.
//! BATCHING: one query against N contiguous vectors. Row-major means one horizontal sum per row; the BLOCKED (8 rows per block,
//! dimension-major inside a block) layout puts row j in lane j, so a block of 8 distances needs NO horizontal reduction.
//! EARLY ABANDON: when you only want results below a threshold, stop summing once the partial sum already exceeds it
//! (partial sums of squares only grow). Checked every 16 dims so the branch is cheap.
//! ACCURACY: f32 sums depend on order. A sequential sum has worst-case error ~ n*eps*sum|x|; lanes/pairwise ~ log n; Kahan
//! compensation ~ eps independent of n. Tolerances below are the proven bounds, not magic numbers.
//!
//! VERIFIED: 2000 random vector pairs with dimensions that are NOT multiples of the lane width (1,2,3,7,9,...,1000), zero vectors,
//! one-hot, antipodal (cancellation), huge (1e15) and tiny (1e-15) magnitudes, mixed huge x tiny. Timings are printed, never asserted.
//! COMMON USES: faiss `fvec_L2sqr`/`fvec_inner_product` (AVX2/AVX-512/NEON paths), hnswlib `L2SqrSIMD16ExtAVX`, ScaNN and
//! USearch (f16/i8 storage), pgvector (`vector_l2_squared_distance` plus AVX/FMA multiversioning), Lucene `VectorUtil` (Panama Vector API).
//! Read: https://en.algorithmica.org/hpc/simd/ ; https://doc.rust-lang.org/core/arch/index.html ;
//! https://github.com/facebookresearch/faiss/wiki/Fast-accumulation-of-PQ-and-AQ-codes-(FastScan) ;
//! Higham, "The accuracy of floating point summation" (SIAM J. Sci. Comput. 1993; cited by title, URL not checked) ;
//! https://arxiv.org/abs/1603.09320 (HNSW: distance computations dominate search cost)
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: change `LANES` in `dot_chunked` from 8 to 4 and to 16. Which wins on `dot chunked` in the bench table, and why does the answer depend on whether the data fits in cache?
//!   - [S] Add `dot_unroll8` and compare with `dot_unroll4`. At what accumulator count does GFLOP/s stop improving, and what does that say about FP add latency x throughput on your CPU?
//!   - [M] Break it on purpose: make `l2_via_norms` skip the `.max(0.0)` clamp and find which test in `test_norm_trick_cancellation` first sees a negative distance. Then store `|b|^2` in f64 and re-measure the error.
//!   - [M] Port: write `dot_i8` with `std::arch` (NEON `vdotq_s32` needs the `dotprod` feature, AVX2 `_mm256_maddubs_epi16`) behind runtime detection and keep `assert_eq!` against the exact i64 oracle.
//!   - [A] PROJECT: put the blocked layout and `l2_early_abandon` inside the `ivf_flat` list scan (see `ivf_flat`), then add an f16 rescoring pass like `scalar_binary_quantization_rescoring`; report recall@10 and distance-bytes read per query.

#![allow(clippy::doc_lazy_continuation, clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was
#![allow(clippy::chunks_exact_to_as_chunks)] // `chunks_exact` + `remainder()` is the pattern the header's item 3 teaches

// Read the kernels first, from the plainest to the fastest: portable (scalar, unroll4, chunked, Hamming), then the
// intrinsics for the machine you are on, x86 or arm (the other one is compiled out). dispatch picks one variant and
// builds the derived distances on it. storage holds f16, bf16 and i8; batch holds the matrix layouts, early abandon
// and summation order. bench is the printed benchmark. The checks are in checks/.
#[cfg(target_arch = "aarch64")]
mod arm; // NEON intrinsics
mod batch; // one query vs a matrix, early abandon, summation order
mod bench; // the printed benchmark
pub mod checks;
mod dispatch; // the fn-pointer table, cosine, neg_ip, L2 via norms
mod portable; // scalar, unroll4, chunked, Hamming per byte and per word
mod storage; // f16, bf16, i8 codes and their dot products
#[cfg(target_arch = "x86_64")]
mod x86; // AVX2 + FMA intrinsics, POPCNT

pub use bench::bench;
pub use dispatch::{best_name, variant_names};

/// A seeded xorshift64 generator for the test data and the benchmark.
struct Rng(u64);
impl Rng {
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
    /// Box-Muller standard normal.
    fn gauss(&mut self) -> f32 {
        let (u, v) = (self.unit(), self.unit());
        ((-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()) as f32
    }
}
