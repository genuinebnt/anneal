//! The random-projection checks: the butterfly against the explicit matrix, the JL trials at three values of k, and
//! the variance of the norm ratio against its formula.

use crate::Rng;
use crate::linalg::{Vecs, apply, dist2, norm2, orthonormality_error};
use crate::projection::{
    Dense, Projection, Sparse, Srht, constructions, fwht, hadamard_matrix, jl_dim, max_distortion,
    ratio_stats,
};

/// The butterfly equals the explicit matrix, H is orthogonal and its own inverse, for n = 1 to 128.
pub fn part_hadamard(rng: &mut Rng) {
    for log in 0..=7 {
        let n = 1usize << log;
        let h = hadamard_matrix(n);
        assert!(orthonormality_error(&h) < 1e-12, "H H^T != I at n={n}");
        for _ in 0..20 {
            let x = rng.gauss_vec(n);
            let mut y = x.clone();
            fwht(&mut y);
            assert!(
                dist2(&y, &apply(&h, &x)) < 1e-20,
                "butterfly disagrees with the matrix at n={n}"
            );
            assert!(
                (norm2(&y) - norm2(&x)).abs() <= 1e-10 * norm2(&x),
                "not an isometry"
            );
            fwht(&mut y);
            assert!(dist2(&y, &x) < 1e-20, "H is its own inverse");
        }
    }
    println!(
        "walsh-hadamard: butterfly = explicit matrix, orthogonal, involutive and norm-preserving for n = 1..128"
    );
}

/// The JL trials: at the bound k no more than delta of the trials fail, at k/12 more do. Returns the bound k.
pub fn part_jl(rng: &mut Rng) -> usize {
    let (m, d, eps, delta, trials) = (24usize, 1024usize, 0.5f64, 0.05f64, 200usize);
    let k = jl_dim(m, eps, delta);
    // a point set with both dense and spiky members (spiky points are the hard case for sparse sampling)
    let points: Vecs = (0..m)
        .map(|i| {
            if i % 3 == 0 {
                let mut v = vec![0.0; d];
                v[rng.below(d)] = 10.0;
                v[rng.below(d)] += 3.0 + i as f64;
                v
            } else {
                rng.gauss_vec(d)
            }
        })
        .collect();
    println!(
        "\n=== Johnson-Lindenstrauss: m={m} points in R^{d}, eps={eps}, delta={delta}: bound k = {k} ==="
    );
    println!(
        "  {:<12} {:>5} {:>8} {:>16} {:>14} {:>12}",
        "projection", "k", "trials", "failed (any pair)", "mean worst", "max worst"
    );
    for (name, has_theorem, make) in constructions() {
        for (kk, tr) in [(k / 12, trials), (k / 4, trials), (k, trials)] {
            let worst: Vec<f64> = (0..tr)
                .map(|_| max_distortion(make(kk, d, rng).as_ref(), &points))
                .collect();
            let failed = worst.iter().filter(|&&w| w > eps).count();
            println!(
                "  {name:<12} {kk:>5} {tr:>8} {failed:>16} {:>14.3} {:>12.3}",
                worst.iter().sum::<f64>() / tr as f64,
                worst.iter().fold(0.0f64, |a, &b| a.max(b))
            );
            if kk == k {
                assert!(
                    failed as f64 <= delta * tr as f64,
                    "{name}: {failed}/{tr} trials broke eps at the bound (theorem applies: {has_theorem})"
                );
            }
            if kk == k / 12 {
                assert!(
                    failed as f64 > delta * tr as f64,
                    "{name}: k/12 should be too small, otherwise this experiment shows nothing"
                );
            }
        }
    }
    println!(
        "  (compare the failures at the bound k with the {} the theorem allows: that slack is its conservatism. The smaller k rows show k still matters)",
        (delta * trials as f64) as usize
    );
    for (e, mm) in [(0.1, 1_000_000), (0.2, 1_000_000), (0.5, 1_000_000)] {
        println!(
            "  bound for 1e6 points, eps={e}: k = {}",
            jl_dim(mm, e, 0.05)
        );
    }
    k
}

/// The variance of |Px|^2/|x|^2 matches its formula; SRHT is exact on a one-hot vector, plain sampling loses it.
/// Returns in how many of 500 draws plain coordinate sampling lost the one-hot vector.
pub fn part_variance(rng: &mut Rng) -> usize {
    let (d, k, trials) = (256usize, 32usize, 3000usize);
    let dense = rng.gauss_vec(d);
    let mut onehot = vec![0.0; d];
    onehot[17] = 4.0;
    println!("\n=== variance of |Px|^2/|x|^2 (d={d}, k={k}, {trials} projections each) ===");
    println!(
        "  {:<12} {:<8} {:>8} {:>10} {:>10}",
        "projection", "vector", "mean", "variance", "formula"
    );
    for (vname, x) in [("dense", &dense), ("one-hot", &onehot)] {
        let spiky = x.iter().map(|v| v.powi(4)).sum::<f64>() / norm2(x).powi(2);
        for s in [0usize, 3, 32] {
            let name = if s == 0 {
                "gaussian".to_string()
            } else {
                format!("sparse s={s}")
            };
            let formula = if s == 0 {
                2.0 / k as f64
            } else {
                (2.0 + (s as f64 - 3.0) * spiky) / k as f64
            };
            let make = |r: &mut Rng| -> Box<dyn Projection> {
                if s == 0 {
                    Box::new(Dense::gaussian(k, d, r))
                } else {
                    Box::new(Sparse::new(k, d, s, r))
                }
            };
            let (mean, var) = ratio_stats(x, trials, rng, &make);
            println!("  {name:<12} {vname:<8} {mean:>8.3} {var:>10.4} {formula:>10.4}");
            assert!(
                (mean - 1.0).abs() < 0.04,
                "projection must be unbiased: mean {mean}"
            );
            assert!(
                (var / formula - 1.0).abs() < 0.2,
                "{name} on {vname}: variance {var} vs formula {formula}"
            );
        }
    }
    let (m, v) = ratio_stats(&onehot, 500, rng, &|r| Box::new(Srht::new(k, d, r)));
    println!(
        "  {:<12} {:<8} {m:>8.3} {v:>10.4}   H D spreads the spike over all coordinates",
        "srht", "one-hot"
    );
    assert!(
        (m - 1.0).abs() < 1e-9 && v < 1e-18,
        "every coordinate of H D e_i has magnitude 1/sqrt(d), so any sample is exact"
    );
    // the same coordinate sampling WITHOUT H D: almost always loses the spike entirely
    let lost = (0..500)
        .filter(|_| !Srht::new(k, d, rng).picks.contains(&17))
        .count();
    println!(
        "  sampling k of d coordinates without H D loses the one-hot vector completely in {lost}/500 draws"
    );
    assert!(lost > 350);
    let sp = Sparse::new(k, d, 32, rng);
    println!(
        "  work per vector: dense {} multiply-adds, sparse s=32 about {} ({} stored in this draw)",
        k * d,
        k * d / 32,
        sp.nonzeros()
    );
    lost
}
