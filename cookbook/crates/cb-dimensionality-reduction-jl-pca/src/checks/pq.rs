//! Product quantisation after four rotations: raw, PCA sorted, random, and eigenvalue allocation.

use crate::Rng;
use crate::linalg::{Vecs, apply_all, dist2, orthonormality_error, random_orthonormal, sub};
use crate::pca::Pca;
use crate::pq::{PqResult, allocate, eval_pq};

/// PQ after four rotations; eigenvalue allocation must win. Returns (distortion, recall@10) per rotation.
pub(crate) fn part_opq(
    pca: &Pca,
    data: &[Vec<f64>],
    queries: &[Vec<f64>],
    truth: &[Vec<usize>],
    rng: &mut Rng,
) -> Vec<(f64, f64)> {
    let (d, m) = (data[0].len(), 8);
    let alloc = allocate(&pca.values, m);
    let mut seen: Vec<usize> = alloc.concat();
    seen.sort();
    assert_eq!(
        seen,
        (0..d).collect::<Vec<_>>(),
        "allocation must be a permutation"
    );
    assert!(
        alloc.iter().all(|b| b.len() == d / m),
        "blocks must be equally sized"
    );
    let opq_axes: Vecs = alloc
        .concat()
        .into_iter()
        .map(|i| pca.axes[i].clone())
        .collect();
    assert!(orthonormality_error(&opq_axes) < 1e-10);
    let random = random_orthonormal(d, d, rng);
    let centred = |xs: &[Vec<f64>]| -> Vecs { xs.iter().map(|x| sub(x, &pca.mean)).collect() };
    let (cd, cq) = (centred(data), centred(queries));
    let setups: [(&str, Vecs, Vecs); 4] = [
        ("raw coordinates", cd.clone(), cq.clone()),
        (
            "PCA only (sorted)",
            apply_all(&pca.axes, &cd),
            apply_all(&pca.axes, &cq),
        ),
        (
            "random rotation",
            apply_all(&random, &cd),
            apply_all(&random, &cq),
        ),
        (
            "eigenvalue allocation",
            apply_all(&opq_axes, &cd),
            apply_all(&opq_axes, &cq),
        ),
    ];
    for (name, xd, xq) in &setups {
        // rotation invariance: query-to-point distances are unchanged, so the exact ground truth is the same
        for i in 0..20 {
            let (a, b) = (dist2(&cq[i], &cd[i * 7]), dist2(&xq[i], &xd[i * 7]));
            assert!(
                (a - b).abs() < 1e-8 * a.max(1.0),
                "{name} changed a distance"
            );
        }
    }
    println!(
        "\n=== OPQ-style rotation before PQ (m={m} blocks x 16 centroids = {} bits/vector; 3 k-means seeds averaged) ===",
        m * 4
    );
    println!(
        "  {:<22} {:>12} {:>10} {:>12}  variance share per block",
        "rotation", "distortion", "recall@10", "recall@10|50"
    );
    let mut out = vec![];
    for (name, xd, xq) in &setups {
        let runs: Vec<PqResult> = (0..3).map(|_| eval_pq(xd, xq, truth, m, rng)).collect();
        let avg =
            |f: &dyn Fn(&PqResult) -> f64| runs.iter().map(f).sum::<f64>() / runs.len() as f64;
        let (dist, r10, r50) = (
            avg(&|r| r.distortion),
            avg(&|r| r.recall10),
            avg(&|r| r.recall10_at_50),
        );
        let shares: Vec<String> = runs[0]
            .block_share
            .iter()
            .map(|s| format!("{:.0}%", 100.0 * s))
            .collect();
        println!(
            "  {name:<22} {dist:>12.3} {r10:>10.3} {r50:>12.3}  {}",
            shares.join(" ")
        );
        out.push((dist, r10));
    }
    let (raw, sorted, alloc_r) = (out[0], out[1], out[3]);
    assert!(
        alloc_r.0 < raw.0 && alloc_r.0 < sorted.0,
        "eigenvalue allocation should quantise with less error: {out:?}"
    );
    assert!(
        alloc_r.1 > raw.1 + 0.03 && alloc_r.1 > sorted.1 + 0.03,
        "and recall better than raw and PCA-only PQ: {out:?}"
    );
    out
}
