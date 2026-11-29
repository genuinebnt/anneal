//! Checks for smoothing and forecasting: the irregular EWMA, decomposition-lite, and four forecasters each on a series
//! where it should (and should not) win.

use crate::checks::Rng;
use crate::smoothing::{HoltWinters, ar1_fit, ewma_irregular, seasonal_decompose};
use crate::{mae, mean};

pub fn check_ewma(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    // step response independent of how the interval is split into samples
    let tau = 7.0;
    for _ in 0..200 {
        let (e0, c) = (rng.gauss() * 5.0, rng.gauss() * 5.0);
        let (mut t, mut ts, mut xs) = (0.0, vec![0.0], vec![e0]);
        for _ in 0..1 + rng.below(30) {
            t += rng.f64() * 3.0; // gaps may be tiny
            ts.push(t);
            xs.push(c);
        }
        let e = ewma_irregular(&ts, &xs, tau);
        let analytic = c + (e0 - c) * (-(t) / tau).exp();
        assert!(
            (e.last().unwrap() - analytic).abs() < 1e-9,
            "split-independence"
        );
    }
    // zero gap: a repeated timestamp has alpha = 0 and changes nothing
    let e = ewma_irregular(&[0.0, 1.0, 1.0, 2.0], &[0.0, 10.0, 999.0, 10.0], 3.0);
    let e_no_dup = ewma_irregular(&[0.0, 1.0, 2.0], &[0.0, 10.0, 10.0], 3.0);
    assert!((e[3] - e_no_dup[2]).abs() < 1e-12 && (e[2] - e[1]).abs() < 1e-12);
    // regular spacing == fixed-alpha recursion
    let xs: Vec<f64> = (0..50).map(|_| rng.gauss()).collect();
    let ts: Vec<f64> = (0..50).map(|i| i as f64 * 2.0).collect();
    let a = 1.0 - (-2.0f64 / tau).exp();
    let mut s = xs[0];
    let fixed: Vec<f64> = std::iter::once(s)
        .chain(xs[1..].iter().map(|&x| {
            s = a * x + (1.0 - a) * s;
            s
        }))
        .collect();
    assert!(mae(&ewma_irregular(&ts, &xs, tau), &fixed) < 1e-12);
    report.push("\nirregular EWMA: split-independent step response, zero-gap no-op, regular == fixed alpha: ok".to_string());
    report
}

#[allow(clippy::approx_constant)] // 6.2832 is the old file's rounded 2 pi: TAU would change the printed numbers
pub fn check_decomposition(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    let m = 12;
    let pattern: Vec<f64> = (0..m)
        .map(|i| 5.0 * (i as f64 / m as f64 * 6.2832).sin())
        .collect();
    let x: Vec<f64> = (0..240)
        .map(|i| 0.05 * i as f64 + pattern[i % m] + 0.3 * rng.gauss())
        .collect();
    let (trend, seasonal, resid) = seasonal_decompose(&x, m);
    let centred_pattern: Vec<f64> = pattern.iter().map(|p| p - mean(&pattern)).collect();
    let err = seasonal
        .iter()
        .zip(&centred_pattern)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    let rs: Vec<f64> = resid.iter().flatten().copied().collect();
    let rstd = (rs.iter().map(|r| r * r).sum::<f64>() / rs.len() as f64).sqrt();
    report.push(format!(
        "\ndecomposition-lite (period 12, slope 0.05, noise 0.3): max seasonal error {err:.3}, residual std {rstd:.3}"
    ));
    assert!(err < 0.2 && rstd < 0.45 && trend.iter().flatten().count() == 240 - m);
    report
}

#[allow(clippy::approx_constant)] // 6.2832 is the old file's rounded 2 pi: TAU would change the printed numbers
pub fn check_forecasting(rng: &mut Rng) -> Vec<String> {
    let mut report = Vec::new();
    let n = 6000;
    let m = 24;
    // three worlds: each favours a different model
    let mut ar = vec![0.0f64; n];
    for i in 1..n {
        ar[i] = 0.8 * ar[i - 1] + rng.gauss();
    }
    let seasonal: Vec<f64> = (0..n)
        .map(|i| 0.01 * i as f64 + 8.0 * (i as f64 / m as f64 * 6.2832).sin() + 0.5 * rng.gauss())
        .collect();
    let mut walk = vec![0.0f64; n];
    for i in 1..n {
        walk[i] = walk[i - 1] + rng.gauss();
    }
    report.push(
        "\none-step-ahead forecasting MAE on the last 30% (fit/initialise on the first 70%)"
            .to_string(),
    );
    report.push(format!(
        "  {:<14} {:>8} {:>8} {:>10} {:>13}",
        "series", "naive", "AR(1)", "seas.naive", "Holt-Winters"
    ));
    let mut rows = vec![];
    for (name, x) in [
        ("AR(1) phi=.8", &ar),
        ("trend+seasonal", &seasonal),
        ("random walk", &walk),
    ] {
        let split = n * 7 / 10;
        let (mu, phi) = ar1_fit(&x[..split]);
        let mut hw = HoltWinters::init(&x[..split], m, (0.2, 0.02, 0.1));
        for &v in &x[..split] {
            hw.update(v);
        }
        let truth = &x[split..];
        let naive: Vec<f64> = (split..n).map(|i| x[i - 1]).collect();
        let ar_f: Vec<f64> = (split..n).map(|i| mu + phi * (x[i - 1] - mu)).collect();
        let sn: Vec<f64> = (split..n).map(|i| x[i - m]).collect();
        let hwf: Vec<f64> = (split..n)
            .map(|i| {
                let f = hw.forecast1();
                hw.update(x[i]);
                f
            })
            .collect();
        let r = [
            mae(&naive, truth),
            mae(&ar_f, truth),
            mae(&sn, truth),
            mae(&hwf, truth),
        ];
        report.push(format!(
            "  {name:<14} {:>8.3} {:>8.3} {:>10.3} {:>13.3}",
            r[0], r[1], r[2], r[3]
        ));
        rows.push(r);
    }
    assert!(
        rows[0][1] < rows[0][0] && rows[0][1] < rows[0][2],
        "AR(1) wins on an AR(1) process"
    );
    assert!(
        rows[1][3] < rows[1][2] && rows[1][3] < rows[1][0] && rows[1][3] < rows[1][1],
        "Holt-Winters wins on trend + seasonality"
    );
    assert!(
        rows[2][0] <= rows[2][2] && rows[2][0] < rows[2][3],
        "naive beats seasonal-naive and HW on a random walk"
    );
    assert!(
        rows[2][1] < rows[2][0] * 1.05,
        "AR(1) fitted on a random walk degenerates to ~naive (phi near 1)"
    );
    report
}
