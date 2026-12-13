//! Sections 5 and 6: Dekker against FMA, Kahan's determinant on ill-conditioned rows, `fsum` against an i128 oracle,
//! and the measured error of each summation.

use crate::checks::{Rng, panics};
use crate::compensated::{
    fsum, kahan_det, kahan_sum, naive_det, naive_sum, neumaier_sum, pairwise_sum, two_prod_dekker,
    two_prod_fma,
};

pub fn fma_study(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    let (mut naive_err, mut kahan_err) = (0.0f64, 0.0f64);
    for _ in 0..2000 {
        let a = rng.unit() * 1e3;
        let b = rng.unit() * 1e3;
        assert_eq!(
            two_prod_dekker(a, b),
            two_prod_fma(a, b),
            "Dekker == FMA error term"
        );
        // ill-conditioned determinant: rows nearly parallel
        let (a1, b1) = (rng.unit(), rng.unit());
        let eps = 1e-9 * rng.unit();
        let (c1, d1) = (a1 * (1.0 + eps), b1 * (1.0 + eps));
        // exact value from the exact product expansions
        let (p1, e1) = two_prod_fma(a1, d1);
        let (p2, e2) = two_prod_fma(b1, c1);
        let exact = fsum(&[p1, e1, -p2, -e2]);
        naive_err += (naive_det(a1, b1, c1, d1) - exact).abs();
        kahan_err += (kahan_det(a1, b1, c1, d1) - exact).abs();
    }
    out.push(format!(
        "fma: Dekker two_prod == fma two_prod on 2000 pairs; 2x2 det abs error sum naive {naive_err:.3e} vs Kahan/fma {kahan_err:.3e}"
    ));
    assert!(kahan_err < naive_err / 10.0);
    out
}

pub fn summation_study(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();
    // the classic: Kahan loses to Neumaier when a huge term arrives between small ones
    let v = [1.0, 1e100, 1.0, -1e100];
    out.push(format!(
        "sum of [1, 1e100, 1, -1e100] (true 2): naive {}, kahan {}, neumaier {}, pairwise {}, exact {}",
        naive_sum(&v),
        kahan_sum(&v),
        neumaier_sum(&v),
        pairwise_sum(&v),
        fsum(&v)
    ));
    assert_eq!(
        (naive_sum(&v), kahan_sum(&v), neumaier_sum(&v), fsum(&v)),
        (0.0, 0.0, 2.0, 2.0)
    );

    let inf = f64::INFINITY;
    assert_eq!(
        (fsum(&[inf, 1.0]), fsum(&[1.0, -inf, f64::MAX, f64::MAX])),
        (inf, -inf)
    );
    assert!(fsum(&[inf, -inf]).is_nan() && fsum(&[f64::NAN, 1.0]).is_nan());
    assert!(panics(|| {
        fsum(&[f64::MAX, f64::MAX, -f64::MAX]);
    }));

    // exact oracle: integers m * 2^s with 52-bit m are exact doubles; sum them in i128 and round once
    for case in 0..2000 {
        let n = 1 + (rng.next() % 40) as usize;
        let mut ints = 0i128;
        let mut xs = vec![];
        for _ in 0..n {
            let m = rng.range(-(1 << 52), 1 << 52) as i128;
            let s = (rng.next() % 50) as u32;
            ints += m << s;
            xs.push((m << s) as f64);
        }
        assert_eq!(
            fsum(&xs),
            ints as f64,
            "fsum is the correctly rounded exact sum (case {case})"
        );
    }
    out.push(
        "fsum: 2000 random integer-valued sets equal the i128 oracle rounded once".to_string(),
    );

    // measured error: heavy cancellation, mixed magnitudes
    let sets = 300;
    let mut err = [0.0f64; 4];
    for _ in 0..sets {
        let xs: Vec<f64> = (0..4000)
            .map(|_| rng.unit() * 10f64.powi(rng.range(-3, 8) as i32))
            .collect();
        let exact = fsum(&xs);
        let scale: f64 = xs.iter().map(|x| x.abs()).sum();
        for (i, f) in [naive_sum, kahan_sum, neumaier_sum, pairwise_sum]
            .iter()
            .enumerate()
        {
            err[i] += (f(&xs) - exact).abs() / scale;
        }
    }
    let names = ["naive", "kahan", "neumaier", "pairwise"];
    out.push(format!(
        "mean |error| / sum|x| over {sets} sets of 4000 terms (1e-3..1e8 magnitudes):"
    ));
    for i in 0..4 {
        out.push(format!("  {:<9} {:.3e}", names[i], err[i] / sets as f64));
    }
    assert!(
        err[1] <= err[0] && err[2] <= err[0] && err[3] <= err[0],
        "every compensated/tree variant beats naive"
    );
    assert!(
        err[2] <= err[1] * 1.5,
        "Neumaier is at least as good as Kahan up to noise"
    );
    // order dependence: reversing the data changes the naive result (floating addition is not associative)
    let xs: Vec<f64> = (0..4000)
        .map(|_| rng.unit() * 10f64.powi(rng.range(-3, 8) as i32))
        .collect();
    let mut r = xs.clone();
    r.reverse();
    out.push(format!(
        "  naive forward vs reversed differ: {}; exact sums equal: {}",
        naive_sum(&xs) != naive_sum(&r),
        fsum(&xs) == fsum(&r)
    ));
    assert_eq!(fsum(&xs), fsum(&r));
    out
}
