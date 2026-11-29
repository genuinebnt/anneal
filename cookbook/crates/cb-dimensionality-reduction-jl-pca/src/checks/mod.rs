//! The checks, one file per part of the header. The binary calls `run`, which runs them all in the order of the old
//! single file from ONE generator, so its output is the same on every run. `tests/checks.rs` runs `run` once and pins
//! a few of its numbers, and also runs each part on its own from a fresh generator.

mod pca; // PCA identities, power iteration, whitening
mod pq; // PQ after four rotations
mod prefixes; // Matryoshka-style prefixes and the early-abandon scan
mod projections; // Walsh-Hadamard, JL trials, norm-ratio variance

use crate::Rng;
use crate::linalg::{Vecs, apply, random_orthonormal, topk};

pub use projections::{part_hadamard, part_jl, part_variance};

/// The seed of the binary's one generator.
pub const SEED: u64 = 0x876_876;

/// A few of the numbers the binary prints, so a test can pin the exact run.
#[derive(Debug, Clone)]
pub struct Summary {
    /// The JL bound k for 24 points, eps 0.5, delta 0.05.
    pub jl_k: usize,
    /// Of 500 draws, how many lost the one-hot vector when sampling coordinates without H D.
    pub lost_without_hd: usize,
    pub reduction: Reduction,
}

/// What the parts on the anisotropic data measured.
#[derive(Debug, Clone)]
pub struct Reduction {
    /// recall@10 of whitened vectors against the L2 truth.
    pub whitened_recall: f64,
    /// (distortion, recall@10) of PQ after: raw coordinates, PCA sorted, a random rotation, eigenvalue allocation.
    pub pq: Vec<(f64, f64)>,
    /// Percent of coordinates the early-abandon scan read, in the PCA basis and in a random basis.
    pub scan_read_percent: (f64, f64),
}

/// "Real-like" anisotropic data: independent axes with geometrically decaying scale, grouped in clusters, then rotated inside
/// small coordinate blocks so that coordinates are correlated but high variance stays concentrated in the early coordinates.
fn anisotropic(n: usize, d: usize, rng: &mut Rng) -> Vecs {
    let scale: Vec<f64> = (0..d)
        .map(|i| 4.0 * 0.85f64.powi(i as i32) + 0.05)
        .collect();
    let centres: Vecs = (0..20)
        .map(|_| (0..d).map(|i| rng.gauss() * scale[i]).collect())
        .collect();
    let blocks: Vec<Vecs> = (0..d / 4).map(|_| random_orthonormal(4, 4, rng)).collect();
    (0..n)
        .map(|_| {
            let c = &centres[rng.below(centres.len())];
            let raw: Vec<f64> = (0..d)
                .map(|i| c[i] + rng.gauss() * scale[i] * 0.6)
                .collect();
            raw.chunks(4)
                .zip(&blocks)
                .flat_map(|(chunk, r)| apply(r, chunk))
                .collect()
        })
        .collect()
}

/// The parts on 2000 anisotropic points in 48 dimensions (plus 100 queries): PCA, whitening, PQ rotations and prefixes.
pub fn reduction_on_anisotropic_data(rng: &mut Rng) -> Reduction {
    let (n, nq, d) = (2000usize, 100usize, 48usize);
    let mut all = anisotropic(n + nq, d, rng);
    let queries = all.split_off(n);
    let data = all;
    let truth: Vec<Vec<usize>> = queries.iter().map(|q| topk(q, &data, 10)).collect();
    let pca = pca::part_pca(&data, rng);
    let whitened_recall = pca::part_whitening(&pca, &data, &queries, &truth);
    let pq = pq::part_opq(&pca, &data, &queries, &truth, rng);
    let scan_read_percent = prefixes::part_prefixes(&pca, &data, &queries, &truth, rng);
    Reduction {
        whitened_recall,
        pq,
        scan_read_percent,
    }
}

/// Everything the binary does, in order, from one generator seeded with `SEED`. Prints the report as it goes and
/// panics when a check fails.
pub fn run() -> Summary {
    let mut rng = Rng::new(SEED);
    part_hadamard(&mut rng);
    let jl_k = part_jl(&mut rng);
    let lost_without_hd = part_variance(&mut rng);
    let reduction = reduction_on_anisotropic_data(&mut rng);
    println!("\nall dimensionality reduction checks passed");
    Summary {
        jl_k,
        lost_without_hd,
        reduction,
    }
}
