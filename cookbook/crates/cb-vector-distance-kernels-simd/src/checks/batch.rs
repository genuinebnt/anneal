//! The norm trick's cancellation, the batch layouts, early abandon, and the order dependence of float sums.

use crate::Rng;
use crate::batch::{
    BlockedMat, batch_dot_rowmajor, l2_early_abandon, sum_kahan, sum_lanes, sum_naive,
};
use crate::checks::support::{EPS, assert_close, dot_f64, l2_f64};
use crate::dispatch::{best, l2_via_norms};

pub fn test_norm_trick_cancellation() {
    // Near-duplicate vectors with a large common offset: the true distance is tiny, the norms are huge.
    let mut rng = Rng(0xc0ffee);
    let dim = 256;
    let base: Vec<f32> = (0..dim).map(|_| 100.0 + rng.gauss()).collect();
    let k = best();
    let (mut direct_err, mut trick_err) = (0.0f64, 0.0f64);
    for _ in 0..200 {
        let b: Vec<f32> = base.iter().map(|x| x + rng.gauss() * 1e-3).collect();
        let truth = l2_f64(&base, &b);
        direct_err = direct_err.max(((k.l2)(&base, &b) as f64 - truth).abs() / truth);
        let v = l2_via_norms(k, &base, (k.dot)(&base, &base), &b, (k.dot)(&b, &b)) as f64;
        trick_err = trick_err.max((v - truth).abs() / truth);
    }
    println!(
        "near-duplicates at offset 100: relative error of squared L2 -> direct {direct_err:.1e}, norm trick {trick_err:.1e}"
    );
    assert!(direct_err < 1e-3);
    assert!(
        trick_err > direct_err * 10.0,
        "cancellation should visibly hurt the norm trick"
    );
}

pub fn test_batch_and_early_abandon() {
    let mut rng = Rng(0xba7c4);
    let k = best();
    for &(rows, dim) in &[
        (1usize, 5usize),
        (7, 33),
        (8, 64),
        (9, 100),
        (100, 129),
        (257, 768),
    ] {
        let mat: Vec<f32> = (0..rows * dim).map(|_| rng.gauss()).collect();
        let q: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        let mut row_out = vec![0.0f32; rows];
        batch_dot_rowmajor(k, &q, &mat, dim, &mut row_out);
        let mut blk_out = vec![f32::NAN; rows];
        BlockedMat::from_rows(&mat, dim).dot_all(&q, &mut blk_out);
        for r in 0..rows {
            let (want, abs) = dot_f64(&q, &mat[r * dim..(r + 1) * dim]);
            let tol = (dim as f64 + 8.0) * EPS * abs;
            assert_close("row-major batch", row_out[r] as f64, want, tol);
            assert_close("blocked batch", blk_out[r] as f64, want, tol);
        }
    }
    // early abandon: exact when the true distance is under the bound, > bound (and <= truth) when it is over
    let mut saved = 0usize;
    let mut total = 0usize;
    for _ in 0..2000 {
        let dim = [16usize, 20, 100, 129, 768][rng.below(5)];
        let a: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        let b: Vec<f32> = (0..dim).map(|_| rng.gauss()).collect();
        let truth = l2_f64(&a, &b);
        let bound = (truth * (0.2 + 1.6 * rng.unit())) as f32;
        let (got, read) = l2_early_abandon(&a, &b, bound);
        total += dim;
        saved += dim - read;
        if truth <= bound as f64 * 0.999 {
            assert_close(
                "early abandon (finished)",
                got as f64,
                truth,
                4.0 * (dim as f64 + 8.0) * EPS * truth,
            );
            assert_eq!(read, dim);
        } else if truth > bound as f64 * 1.001 {
            assert!(
                got > bound || read == dim,
                "abandoned result must exceed the bound"
            );
            assert!(
                got as f64 <= truth * (1.0 + 1e-4),
                "partial sum cannot exceed the full distance"
            );
        }
    }
    println!(
        "blocked and row-major batch kernels agree with the oracle; early abandon skipped {:.0}% of the dimension reads",
        100.0 * saved as f64 / total as f64
    );
    assert!(saved > 0);
}

pub fn test_summation() {
    let n = 2_000_000;
    let x: Vec<f32> = vec![0.1; n];
    let exact = 0.1f32 as f64 * n as f64;
    let (e_naive, e_lanes, e_kahan) = (
        (sum_naive(&x) as f64 - exact).abs() / exact,
        (sum_lanes(&x) as f64 - exact).abs() / exact,
        (sum_kahan(&x) as f64 - exact).abs() / exact,
    );
    println!(
        "sum of 2e6 x 0.1f32, relative error: naive {e_naive:.1e}, 16 lanes {e_lanes:.1e}, Kahan {e_kahan:.1e}"
    );
    assert!(e_kahan <= e_lanes + 1e-12 && e_lanes < e_naive && e_kahan < 1e-6);
    // order dependence: the same multiset summed forwards and backwards is not bit-identical in general
    let mut rng = Rng(0x0dd);
    let v: Vec<f32> = (0..10_000)
        .map(|_| rng.gauss() * 10f32.powi(rng.below(6) as i32 - 3))
        .collect();
    let rev: Vec<f32> = v.iter().rev().copied().collect();
    let (f, r) = (sum_naive(&v), sum_naive(&rev));
    println!(
        "same numbers, forward vs reverse order: {f:e} vs {r:e} (bit-identical: {})",
        f.to_bits() == r.to_bits()
    );
    let oracle: f64 = v.iter().map(|x| *x as f64).sum();
    let abs: f64 = v.iter().map(|x| x.abs() as f64).sum();
    for s in [f, r, sum_lanes(&v), sum_kahan(&v)] {
        assert!(
            (s as f64 - oracle).abs() <= 10_000.0 * EPS * abs,
            "sum outside the n*eps*sum|x| bound"
        );
    }
    // consequence for search: two kernels can disagree in the last bits, so equal-distance ties must be broken by id, not by float luck.
}
