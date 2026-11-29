//! Checks for the detectors: false alarms on null noise, detection delay after a shift, precision and recall on
//! spikes, and PELT against the quadratic dynamic program and binary segmentation.

use crate::anomaly::{cusum_alarms, ewma_chart_alarms, robust_z_alarms};
use crate::changepoint::{binseg, objective, optimal_partition_quadratic, pelt};
use crate::checks::Rng;

#[allow(clippy::needless_range_loop)] // `i` is both the index that gets a spike and the label in `truth`
pub fn check_anomaly(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    // 1. false alarms per sample on null noise
    let (trials, len) = (400, 500);
    let (mut fz, mut fc, mut fe) = (0, 0, 0);
    for _ in 0..trials {
        let x: Vec<f64> = (0..len).map(|_| rng.gauss()).collect();
        fz += robust_z_alarms(&x, 50, 3.5).len();
        fc += cusum_alarms(&x, 0.0, 1.0, 0.5, 5.0).len();
        fe += ewma_chart_alarms(&x, 0.0, 1.0, 0.2, 3.0).len();
    }
    let per = (trials * len) as f64;
    report.push(format!(
        "\nanomaly detectors on {trials} null series of {len} samples: false alarms per 1000 samples"
    ));
    report.push(format!(
        "  robust z (w=50, 3.5): {:.2}   CUSUM (k=.5, h=5): {:.2}   EWMA chart (l=.2, L=3): {:.2}",
        fz as f64 / per * 1000.0,
        fc as f64 / per * 1000.0,
        fe as f64 / per * 1000.0
    ));
    assert!(
        (fz as f64 / per) < 0.01 && (fc as f64 / per) < 0.01 && (fe as f64 / per) < 0.01,
        "bounded false-positive rate"
    );

    // 2. detection delay after a mean shift at t0
    report.push("  detection delay (samples after a shift at t=100; mean over 400 runs; missed in parentheses)".to_string());
    report.push(format!(
        "  {:>6} {:>14} {:>14} {:>14}",
        "shift", "robust z", "CUSUM", "EWMA chart"
    ));
    let t0 = 100;
    for shift in [0.5, 1.0, 2.0, 3.0, 5.0] {
        let mut cols = vec![];
        for det in 0..3 {
            let (mut sum, mut hit, mut miss) = (0usize, 0usize, 0usize);
            for _ in 0..400 {
                let x: Vec<f64> = (0..400)
                    .map(|i| rng.gauss() + if i >= t0 { shift } else { 0.0 })
                    .collect();
                let alarms = match det {
                    0 => robust_z_alarms(&x, 50, 3.5),
                    1 => cusum_alarms(&x, 0.0, 1.0, 0.5, 5.0),
                    _ => ewma_chart_alarms(&x, 0.0, 1.0, 0.2, 3.0),
                };
                match alarms.into_iter().find(|&a| a >= t0) {
                    Some(a) => {
                        sum += a - t0;
                        hit += 1;
                    }
                    None => miss += 1,
                }
            }
            cols.push((sum as f64 / hit.max(1) as f64, miss));
        }
        report.push(format!(
            "  {shift:>5.1}σ {:>9.1} ({:>3}) {:>9.1} ({:>3}) {:>9.1} ({:>3})",
            cols[0].0, cols[0].1, cols[1].0, cols[1].1, cols[2].0, cols[2].1
        ));
        if shift == 2.0 {
            assert!(
                cols[1].0 < 10.0 && cols[2].0 < 12.0 && cols[1].1 == 0 && cols[2].1 == 0,
                "CUSUM/EWMA must catch a 2σ shift fast"
            );
        }
        if shift == 1.0 {
            assert!(
                cols[1].0 < 25.0 && cols[2].0 < 25.0 && cols[1].1 == 0,
                "and a 1σ shift within bounded delay"
            );
        }
        if shift == 5.0 {
            assert!(
                cols[0].0 < 5.0 && cols[0].1 == 0,
                "a 5σ shift trips even the single-point z-score at once"
            );
        }
    }

    // 3. spikes: precision and recall of the robust z-score
    let (mut tp, mut fp, mut fnn) = (0, 0, 0);
    for _ in 0..100 {
        let mut x: Vec<f64> = (0..600).map(|_| rng.gauss()).collect();
        let mut truth = vec![];
        for i in 60..600 {
            if rng.chance(0.02) {
                x[i] += if rng.chance(0.5) { 9.0 } else { -9.0 };
                truth.push(i);
            }
        }
        let alarms = robust_z_alarms(&x, 50, 3.5);
        tp += alarms.iter().filter(|a| truth.contains(a)).count();
        fp += alarms.iter().filter(|a| !truth.contains(a)).count();
        fnn += truth.iter().filter(|t| !alarms.contains(t)).count();
    }
    let (prec, rec) = (tp as f64 / (tp + fp) as f64, tp as f64 / (tp + fnn) as f64);
    report.push(format!(
        "  injected ±9σ spikes (2% of samples): precision {prec:.3}, recall {rec:.3} (robust window ignores earlier spikes)"
    ));
    assert!(rec > 0.95 && prec > 0.9);
    report
}

pub fn check_changepoints(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    // PELT is exact: same objective as the O(n^2) dynamic program
    for _ in 0..300 {
        let n = 10 + rng.below(70) as usize;
        let mut level = 0.0;
        let x: Vec<f64> = (0..n)
            .map(|_| {
                if rng.chance(0.06) {
                    level = rng.gauss() * 3.0;
                }
                level + rng.gauss() * 0.5
            })
            .collect();
        let beta = 1.0 + rng.f64() * 10.0;
        let (fp, cps) = pelt(&x, beta);
        let fq = optimal_partition_quadratic(&x, beta);
        assert!(
            (fp - fq).abs() < 1e-7 * (1.0 + fq.abs()),
            "PELT {fp} vs DP {fq}"
        );
        assert!(
            (objective(&x, &cps, beta) - fp).abs() < 1e-6 * (1.0 + fp.abs()),
            "reported changepoints match the objective"
        );
    }
    // piecewise-constant signal with known change points
    let truth = [150usize, 300, 420, 800];
    let means = [0.0, 3.0, -1.0, 2.5, 0.5];
    let n = 1000;
    let x: Vec<f64> = (0..n)
        .map(|i| means[truth.iter().filter(|&&c| i >= c).count()] + rng.gauss())
        .collect();
    let beta = 3.0 * (n as f64).ln();
    let (obj, cps) = pelt(&x, beta);
    let bs = binseg(&x, beta, 5);
    report.push(format!(
        "\nchange points (n = {n}, noise sigma 1, penalty beta = {beta:.1}):"
    ));
    report.push(format!(
        "  true     {truth:?}\n  PELT     {cps:?}  objective {obj:.1}\n  bin.seg. {bs:?}  objective {:.1}",
        objective(&x, &bs, beta)
    ));
    assert_eq!(
        cps.len(),
        truth.len(),
        "no missed or spurious change points"
    );
    assert!(
        cps.iter()
            .zip(&truth)
            .all(|(&c, &t)| (c as i64 - t as i64).abs() <= 6),
        "locations within ±6 samples"
    );
    assert!(
        obj <= objective(&x, &bs, beta) + 1e-9,
        "PELT is optimal, so never worse than greedy binary segmentation"
    );
    // pure noise: no changes at this penalty
    let noise: Vec<f64> = (0..1000).map(|_| rng.gauss()).collect();
    assert!(
        pelt(&noise, beta).1.is_empty(),
        "pure noise must give no change point"
    );
    report
}
