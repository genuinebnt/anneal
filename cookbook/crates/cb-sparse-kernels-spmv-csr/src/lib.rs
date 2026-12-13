//! RECIPE 884 (hpc): sparse kernels: CSR/CSC/COO/ELL/SELL-C-sigma SpMV, merge-path SpMV, SpGEMM, SpTRSV, RCM reordering
//! LEVEL: advanced
//! Use in: graph analytics (PageRank = repeated SpMV), finite elements, iterative solvers (CG/GMRES), GNN message passing.   Run: cargo run --release -p cb-sparse-kernels-spmv-csr
//! COMMON USES: PageRank and BFS-as-linear-algebra, sparse linear solvers, recommender factorisation, circuit simulation, sparse tensors in ML.
//! Course: CMU 15-418/618 (parallel computer architecture) for the load-balancing view; Kreutzer et al. for SELL-C-sigma.
//!
//! A sparse matrix stores only its non-zeros, so SpMV (y = A x) does 2 flops per stored value but reads at least
//! 12-16 bytes per value (value + column index + an x gather): it is memory-bound, and the whole game is (a) a layout
//! that streams, (b) keeping the gather on x cache-friendly, (c) balancing work across threads.
//!
//! Formats implemented here, all over i64 so that every comparison against the dense oracle is EXACT:
//!   * COO  : (row, col, val) triples; duplicates allowed and summed. Easy to build, scatter-style SpMV.
//!   * CSR  : row pointers + column indices + values. The default; row-parallel SpMV has no write conflicts.
//!   * CSC  : CSR of the transpose; SpMV scatters into y (column-oriented).
//!   * ELL  : pad every row to the longest row; regular, SIMD-friendly, wasteful when row lengths vary.
//!   * SELL-C-sigma : sort rows by length inside windows of sigma, cut into chunks of C rows, pad each chunk only to
//!     ITS longest row, store column-major inside the chunk so C rows advance in lock-step (one SIMD lane per row).
//! Kernels: serial, row-parallel (thread::scope over disjoint slices of y), merge-path (Merrill & Garland): split the
//! combined sequence (row ends, non-zeros) into equal diagonals so a single dense row cannot starve one thread.
//! Also Gustavson SpGEMM (row-by-row with a dense accumulator and a marker array), SpTRSV with level scheduling
//! (rows in one level are independent), and reverse Cuthill-McKee to shrink matrix bandwidth (locality of x gathers).
//! Everything is checked against a dense oracle on 1000 random matrices, including empty rows/cols and COO duplicates.
//! Read: Kreutzer et al., "A unified sparse matrix data format for efficient general sparse matrix-vector multiplication
//!   on modern processors with wide SIMD units" https://arxiv.org/abs/1307.6209
//! Read: Merrill & Garland, "Merge-based parallel sparse matrix-vector multiplication" (SC16; cited by title, not re-read here)
//! Read: Templates for the Solution of Linear Systems (storage formats) https://www.netlib.org/linalg/html_templates/node91.html
//! Read: Cuthill-McKee https://en.wikipedia.org/wiki/Cuthill%E2%80%93McKee_algorithm and SuiteSparse collection https://sparse.tamu.edu/
//! TRY NEXT:
//!   - [S] Change `Sell::from_csr` to use sigma = 1 (no sorting) and print `stored()` on the skewed matrix; predict first how much padding returns.
//!   - [S] Add a `Csr::spmv_transpose` (y = A^T x) that scatters like CSC; assert it equals `csc_spmv` on the 1000 random matrices.
//!   - [M] Predict then measure: how does `spmv_merge` fixup count (the Vec returned per thread) grow with thread count T on the skewed matrix? Print it.
//!   - [M] Port `spmv_csr` to f32 + `chunks_exact(4)` accumulators (see loop_optimization_ladder) and compare GFLOP/s on the uniform matrix.
//!   - [A] PROJECT: build PageRank (power iteration over a CSR of a random graph) using `spmv_merge`, reorder the graph with `rcm` first, and
//!     measure iterations/s before and after; combine with parallel_sample_sort_radix (sort edges by (src,dst) to build CSR) for the loader.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: coo (the dense oracle and the simplest format), csr (the default format), csc_ell
// (two formats built from CSR), sell (SELL-C-sigma), parallel (row-parallel and merge-path SpMV), then the other
// kernels: spgemm, sptrsv and rcm. The checks, their generators and the timed demos live in `checks/`.
mod coo; // the dense oracle and COO triples
mod csc_ell; // CSC (the transpose) and ELL (rows padded to the longest)
mod csr; // compressed sparse rows: build, transpose, permute, bandwidth
mod parallel; // row-parallel and merge-path SpMV
mod rcm; // reverse Cuthill-McKee reordering
mod sell; // SELL-C-sigma: sorted windows, padded chunks
mod spgemm; // Gustavson sparse matrix times sparse matrix
mod sptrsv; // triangular solve, serial and level-scheduled

pub mod checks;

/// The seeded xorshift generator every check and demo draws from. The binary threads ONE generator through all of
/// them, in order, so each check sees the stream the one before it left.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// uniform in 0..n (n > 0)
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// small signed value in -3..=3 so products stay tiny and sums exact
    fn val(&mut self) -> i64 {
        self.below(7) as i64 - 3
    }
}
