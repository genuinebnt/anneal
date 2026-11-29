//! RECIPE 876 (vectors): dimensionality reduction for vector search: Johnson-Lindenstrauss projections (Gaussian, sparse, Hadamard), PCA, whitening, OPQ-style rotation before PQ, Matryoshka-style prefixes.
//! LEVEL: intermediate
//! Use in: shrinking embeddings to save memory and scan time, preparing vectors for product quantisation, two-stage retrieval with short prefixes.   Run: cargo run --release -p cb-dimensionality-reduction-jl-pca
//!
//! TWO FAMILIES. RANDOM PROJECTION never looks at the data: it comes with a worst-case guarantee for ANY point set, but spends dimensions
//! evenly. PCA looks at the data: it is the best linear reduction for squared reconstruction error on the data it was fitted on, promises
//! nothing about individual pairs, and must be refitted when the data drifts.
//!
//! JOHNSON-LINDENSTRAUSS. For m points, a random linear map R^D -> R^k with k = O(log m / eps^2) keeps EVERY pairwise squared distance
//! within a factor 1 +- eps with high probability; k does not depend on D. For a Gaussian matrix with entries N(0, 1/k), one fixed pair has
//!     P( | |Px|^2/|x|^2 - 1 | > eps ) <= 2 exp( -k (eps^2 - eps^3) / 4 ).
//! A union bound over the m(m-1)/2 pairs with total failure probability delta gives  k >= 4 ln( m(m-1)/delta ) / (eps^2 - eps^3).
//! The bound is CONSERVATIVE (union bounds ignore dependence); the run measures how much. Note how fast it grows as eps shrinks, and that it
//! can exceed D: JL is a statement about very high D, not a way to get 128-dim vectors down to 32 with 10% error.
//! Three constructions:
//!   * GAUSSIAN: dense, O(kD) per vector. |Px|^2/|x|^2 is chi-squared(k)/k: mean 1, variance 2/k, for every x.
//!   * SPARSE (Achlioptas; Li, Hastie, Church): entries +-sqrt(s/k) with probability 1/(2s) each, else 0. Only 1/s of the work. The variance
//!     of |Px|^2/|x|^2 is ( 2 + (s - 3) * sum x_i^4 / |x|^4 ) / k. With s = 3 (Achlioptas) it is exactly 2/k for every x. With large s it
//!     depends on how SPIKY x is: for a one-hot vector it is (s - 1)/k.
//!   * SRHT / fast JL (Ailon and Chazelle): sqrt(D/k) * S H D, where D flips signs at random, H is the orthonormal Walsh-Hadamard
//!     transform (O(D log D) by the butterfly) and S keeps k random coordinates. H D smears a spiky vector evenly over all coordinates,
//!     which is what makes plain coordinate sampling safe afterwards. Without H D, sampling a one-hot vector usually returns zero.
//!     Its tail bound has extra log factors, so the Gaussian formula above is NOT a theorem for it; here it is only measured.
//!
//! PCA. Centre the data, form the covariance C = X^T X / n, diagonalise C = V diag(l1 >= l2 >= ...) V^T, keep the first k columns of V. The
//! mean squared reconstruction error on the fitted data is EXACTLY the sum of the discarded eigenvalues (checked for every k), and no other
//! k-dimensional affine subspace does better (Eckart-Young). Two solvers: cyclic JACOBI rotations (all eigenpairs, very accurate, O(d^3)
//! per sweep, fine to a few hundred dims) and POWER ITERATION with deflation (top few only; slow when neighbouring eigenvalues are close).
//! WHITENING divides each PCA coordinate by sqrt(lambda) so the covariance becomes the identity. It CHANGES THE METRIC (to Mahalanobis
//! distance): low-variance directions, often noise, are amplified. It helps when the useful signal is not in the high-variance directions;
//! if plain L2 is your ground truth, it makes results worse (measured below).
//!
//! OPQ-STYLE ROTATION. Product quantisation cuts the vector into m blocks and gives each block the same code budget. If one block holds most
//! of the variance it is quantised badly while the others waste bits. Any orthogonal rotation keeps L2 distances unchanged, so rotate first.
//! PCA ALONE is the wrong rotation: it sorts variance, which packs the large components into the first block. EIGENVALUE ALLOCATION (the
//! parametric solution in Ge et al., "Optimized Product Quantization") deals the principal components to blocks, largest first, always
//! to the block whose PRODUCT of eigenvalues is smallest and still has room. Full OPQ also optimises the rotation iteratively against the
//! codebooks; that step is not implemented here.
//!
//! MATRYOSHKA-STYLE PREFIXES. Matryoshka embedding models are TRAINED so that the first d' coordinates are a usable embedding on their own.
//! Training is out of scope: here PCA ordering stands in (importance sorted by coordinate), and a random rotation of the same data is the
//! control where information is spread evenly. A prefix gives (a) cheaper first-stage search then full-dimension rerank, and (b) for L2 an
//! EXACT LOWER BOUND: partial squared distance only grows as coordinates are added, so a scan can stop early without changing results.
//! For cosine similarity, re-normalise after truncating (and note the lower-bound trick above is for L2 only).
//!
//! VERIFIED: the fast Hadamard transform equals the explicit matrix, H H^T = I, H(H x) = x and |H x| = |x|; for a fixed seed, over 200
//! independent trials per construction at the Gaussian-bound k, the fraction of trials with ANY pair outside 1 +- eps is <= delta (Gaussian
//! and Achlioptas: the theorem's promise; SRHT: measurement only), and at k/12 more than delta of trials fail; the variance of the norm
//! ratio matches the formulas on dense and one-hot vectors; coordinate sampling without H D loses a one-hot vector; eigenvectors are
//! orthonormal with tiny residual |Cv - lv|, trace is preserved, power iteration agrees with Jacobi, reconstruction MSE equals the discarded
//! eigenvalue sum for EVERY k and beats random subspaces; whitened covariance is the identity; rotations keep distances; eigenvalue
//! allocation lowers PQ distortion and raises recall over raw and PCA-only PQ on this anisotropic data; PCA prefixes beat random-rotation
//! prefixes in recall; prefix-pruned exact search returns exactly the brute-force result.
//! LIMITS: the PQ, whitening and prefix comparisons are measurements on one synthetic anisotropic distribution, where the importance of
//! directions is very uneven. On isotropic data none of PCA, OPQ rotation or PCA prefixes has anything to exploit.
//!
//! COMMON USES: Faiss `PCAMatrix`, `OPQMatrix`, `RandomRotationMatrix` pre-transforms, OpenAI/Nomic style truncatable embeddings with
//! rerank, random rotation before 1-bit codes (RaBitQ), sketching in numerical linear algebra, feature hashing's cousin in ML pipelines.
//! Read: Dasgupta and Gupta, "An Elementary Proof of a Theorem of Johnson and Lindenstrauss" (cited by title); Achlioptas,
//! "Database-friendly random projections" (cited by title); Li, Hastie and Church, "Very sparse random projections" (cited by title);
//! Ailon and Chazelle, "The fast Johnson-Lindenstrauss transform" (cited by title); Ge, He, Ke and Sun, "Optimized Product Quantization" (cited
//! by title); Matryoshka Representation Learning, Kusupati et al. https://arxiv.org/abs/2205.13147 ;
//! https://github.com/facebookresearch/faiss/wiki/Pre--and-post-processing
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: halve eps in `jl_trials`. By what factor must k grow, and does the empirical failure rate move?
//!   - [S] Sweep s in {1, 3, 10, 32, 100} for `Sparse` on a one-hot vector and compare the measured variance with (s-1)/k.
//!   - [M] Add the Ky Fan check: for random orthonormal k-frames W, trace(W^T C W) <= l1 + ... + lk. Why is this the same fact as Eckart-Young?
//!   - [M] Implement the non-parametric OPQ loop: alternate (train PQ on RX) and (solve for the orthogonal R that best maps X to its
//!     reconstructions). You will need an SVD; build it from `jacobi` on A^T A and discuss when that loses precision.
//!   - [A] PROJECT: put eigenvalue-allocated PQ or SQ codes behind the rescoring pipeline of `scalar_binary_quantization_rescoring` and
//!     report bytes per vector against recall@10 with and without the rotation.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order of the header: linalg (vectors, linear maps, exact k-NN), projection (the
// Walsh-Hadamard transform and the three JL constructions), pca (two eigensolvers and the fitted PCA), and pq (a tiny
// product quantiser and eigenvalue allocation). The checks, one file per part of the header, are in checks/.
pub mod checks;
mod linalg; // dot, dist2, row-list linear maps, random orthonormal rows, top-k and recall
mod pca; // mean, covariance, Jacobi, power iteration, Pca, reconstruction error
mod pq; // product quantiser, k-means++, eigenvalue allocation, eval_pq
mod projection; // fwht, Dense, Sparse, Srht, the JL bound, distortion and norm-ratio stats

/// The seeded xorshift64 generator every part draws from. The seed must not be zero.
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
    fn gauss(&mut self) -> f64 {
        let (u, v) = (self.unit(), self.unit());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
    fn gauss_vec(&mut self, n: usize) -> Vec<f64> {
        (0..n).map(|_| self.gauss()).collect()
    }
}
