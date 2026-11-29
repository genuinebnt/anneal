//! The PCA checks: orthonormal eigenvectors, the trace, reconstruction error equal to the discarded eigenvalues for
//! every k, power iteration against Jacobi; then whitening, which changes the metric.

use crate::Rng;
use crate::linalg::{
    Vecs, apply, dist2, dot, mean_recall, orthonormality_error, random_orthonormal, sub,
};
use crate::pca::{Pca, covariance, power_iteration, reconstruction_mse};

/// Fits PCA with Jacobi and checks it. Returns the fitted PCA for the parts after it.
pub(crate) fn part_pca(data: &[Vec<f64>], rng: &mut Rng) -> Pca {
    let d = data[0].len();
    let pca = Pca::fit(data);
    let centred: Vecs = data.iter().map(|x| sub(x, &pca.mean)).collect();
    let cov = covariance(&centred);
    let ortho = orthonormality_error(&pca.axes);
    let residual = pca
        .axes
        .iter()
        .zip(&pca.values)
        .map(|(v, &l)| {
            dist2(
                &apply(&cov, v),
                &v.iter().map(|x| x * l).collect::<Vec<_>>(),
            )
            .sqrt()
        })
        .fold(0.0, f64::max);
    let trace: f64 = (0..d).map(|i| cov[i][i]).sum();
    let total: f64 = pca.values.iter().sum();
    println!(
        "\n=== PCA on {} anisotropic points in R^{d} (Jacobi) ===",
        data.len()
    );
    println!(
        "  |V V^T - I|max = {ortho:.1e}, max |Cv - lv| = {residual:.1e}, trace {trace:.6} vs sum of eigenvalues {total:.6}"
    );
    assert!(ortho < 1e-10, "eigenvectors not orthonormal: {ortho:e}");
    assert!(
        residual < 1e-9 * pca.values[0],
        "eigen residual {residual:e}"
    );
    assert!((trace - total).abs() < 1e-9 * trace);
    assert!(
        pca.values.windows(2).all(|w| w[0] >= w[1]) && pca.values[d - 1] > -1e-9,
        "covariance is positive semi-definite"
    );

    let mut worst_gap = 0.0f64;
    for k in 0..=d {
        let mse = reconstruction_mse(data, &pca.mean, &pca.axes[..k]);
        let discarded: f64 = pca.values[k..].iter().sum();
        worst_gap = worst_gap.max((mse - discarded).abs() / total);
        if k % 8 == 0 {
            let random = reconstruction_mse(data, &pca.mean, &random_orthonormal(k, d, rng));
            println!(
                "  k={k:>2}: reconstruction MSE {mse:>10.5} = discarded eigenvalue sum {discarded:>10.5} | random subspace {random:>10.5}"
            );
            for _ in 0..5 {
                let other = reconstruction_mse(data, &pca.mean, &random_orthonormal(k, d, rng));
                assert!(
                    other + 1e-9 >= mse,
                    "a random {k}-subspace beat PCA: {other} < {mse}"
                );
            }
        }
    }
    assert!(
        worst_gap < 1e-10,
        "reconstruction error must equal the discarded eigenvalue sum (relative gap {worst_gap:e})"
    );

    let (pv, pvec) = power_iteration(&cov, 4, 3000, rng);
    for i in 0..4 {
        let cos = dot(&pvec[i], &pca.axes[i]).abs(); // an eigenvector is defined up to sign
        assert!(
            (pv[i] - pca.values[i]).abs() < 1e-6 * pca.values[0],
            "power iteration eigenvalue {i}: {} vs {}",
            pv[i],
            pca.values[i]
        );
        assert!(
            cos > 0.9999,
            "power iteration eigenvector {i}: |cos| = {cos}"
        );
    }
    println!("  power iteration + deflation agrees with Jacobi on the top 4 pairs");
    pca
}

/// Whitening makes the covariance the identity and changes which neighbours are nearest. Returns its recall@10.
pub(crate) fn part_whitening(
    pca: &Pca,
    data: &[Vec<f64>],
    queries: &[Vec<f64>],
    truth: &[Vec<usize>],
) -> f64 {
    let white = |x: &[f64]| -> Vec<f64> {
        pca.transform(x)
            .iter()
            .zip(&pca.values)
            .map(|(v, l)| v / l.sqrt())
            .collect()
    };
    let wd: Vecs = data.iter().map(|x| white(x)).collect();
    let wq: Vecs = queries.iter().map(|x| white(x)).collect();
    let c = covariance(&wd);
    let err = c
        .iter()
        .enumerate()
        .flat_map(|(i, r)| {
            r.iter()
                .enumerate()
                .map(move |(j, v)| (v - if i == j { 1.0 } else { 0.0 }).abs())
        })
        .fold(0.0, f64::max);
    let rot = mean_recall(&pca.transform_all(queries), &pca.transform_all(data), truth);
    let w = mean_recall(&wq, &wd, truth);
    println!(
        "\n=== whitening ===\n  |cov(whitened) - I|max = {err:.1e}; recall@10 against L2 truth: PCA rotation {rot:.3}, whitened {w:.3} (the metric changed)"
    );
    assert!(
        err < 1e-7,
        "whitened covariance is not the identity: {err:e}"
    );
    assert!(
        (rot - 1.0).abs() < 1e-12,
        "a full-rank rotation plus translation preserves every L2 neighbour"
    );
    assert!(
        w < 0.7,
        "whitening should disagree with L2 neighbours on strongly anisotropic data"
    );
    w
}
