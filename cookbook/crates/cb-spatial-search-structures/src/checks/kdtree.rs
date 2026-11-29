//! Section 1: the k-d tree against brute force in 2, 5, 10 and 20 dimensions, and the curse of dimensionality.

use crate::kdtree::KdTree;
use crate::metrics::dist2;
use crate::rng::Rng;

fn random_points(rng: &mut Rng, n: usize, dim: usize) -> Vec<f64> {
    (0..n * dim).map(|_| rng.unit()).collect()
}

fn brute_knn(pts: &[f64], dim: usize, q: &[f64], k: usize) -> Vec<(f64, usize)> {
    let mut v: Vec<(f64, usize)> = (0..pts.len() / dim)
        .map(|i| (dist2(&pts[i * dim..(i + 1) * dim], q), i))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.truncate(k);
    v
}

pub fn kd_tree(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();

    // ---- 1. k-d tree
    out.push("== k-d tree: nearest neighbour (n = 20000 uniform points, 200 queries)".to_string());
    out.push(
        "   dim | avg nodes visited | % of n | k=10 visited | box query visited / hits".to_string(),
    );
    let n = 20_000;
    let mut fractions = vec![];
    for dim in [2usize, 5, 10, 20] {
        let pts = random_points(rng, n, dim);
        let tree = KdTree::build(&pts, dim);
        let (mut vis_nn, mut vis_k, mut vis_r, mut hits) = (0u64, 0u64, 0u64, 0usize);
        for _ in 0..200 {
            let q: Vec<f64> = (0..dim).map(|_| rng.unit()).collect();
            let (d, i, v) = tree.nearest(&q);
            let want = brute_knn(&pts, dim, &q, 1)[0];
            assert!((d - want.0).abs() < 1e-12 && (dist2(tree.p(i), &q) - want.0).abs() < 1e-12);
            vis_nn += v;
            let (kn, v) = tree.knn(&q, 10);
            let wk = brute_knn(&pts, dim, &q, 10);
            assert_eq!(kn.len(), 10);
            assert!(
                kn.iter().zip(&wk).all(|(a, b)| (a.0 - b.0).abs() < 1e-12),
                "knn dim {dim}"
            );
            vis_k += v;
            // a box with side 0.3 around the query clipped to the cube
            let (lo, hi): (Vec<f64>, Vec<f64>) = q
                .iter()
                .map(|&c| ((c - 0.15).max(0.0), (c + 0.15).min(1.0)))
                .unzip();
            let (mut got, v) = tree.range(&lo, &hi);
            got.sort();
            let want: Vec<usize> = (0..n)
                .filter(|&i| {
                    (0..dim).all(|a| lo[a] <= pts[i * dim + a] && pts[i * dim + a] <= hi[a])
                })
                .collect();
            assert_eq!(got, want, "range dim {dim}");
            vis_r += v;
            hits += got.len();
        }
        let avg = vis_nn as f64 / 200.0;
        fractions.push(avg / n as f64);
        out.push(format!(
            "  {dim:>4} | {avg:>17.0} | {:>5.1}% | {:>12.0} | {:>6.0} / {:.1}",
            100.0 * avg / n as f64,
            vis_k as f64 / 200.0,
            vis_r as f64 / 200.0,
            hits as f64 / 200.0
        ));
    }
    assert!(
        fractions[0] < 0.01,
        "2-D pruning must touch < 1% of the points, got {}",
        fractions[0]
    );
    assert!(
        fractions.windows(2).all(|w| w[0] < w[1]),
        "work grows with dimension: {fractions:?}"
    );
    assert!(
        fractions[3] > 10.0 * fractions[0] && fractions[3] > 0.25,
        "20-D pruning should collapse: {fractions:?}"
    );
    out
}
