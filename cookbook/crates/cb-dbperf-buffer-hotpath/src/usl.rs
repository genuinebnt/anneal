//! The universal scalability law: throughput C(N) = lambda * N / (1 + sigma (N - 1) + kappa N (N - 1)), where `sigma` is
//! contention (waiting for a shared resource) and `kappa` is coherency (the cost of keeping copies agreed, which makes the curve
//! turn down). Fitted by linearizing: with x = N - 1 and y = N / (C(N)/C(1)) - 1 the law is y = sigma x + kappa x (N) , solved
//! by least squares over N >= 2 with C normalized by C(1).

/// Returns `(sigma, kappa)` fitted to `(threads, throughput)` points. Needs the point for 1 thread and at least two others.
pub fn fit(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    let c1 = points.iter().find(|p| p.0 == 1.0)?.1;
    // y = N / (C/C1) - 1 = sigma (N-1) + kappa N (N-1)
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut used = 0;
    for &(n, c) in points {
        if n < 2.0 {
            continue;
        }
        let y = n / (c / c1) - 1.0;
        let (x1, x2) = (n - 1.0, n * (n - 1.0));
        a11 += x1 * x1;
        a12 += x1 * x2;
        a22 += x2 * x2;
        b1 += x1 * y;
        b2 += x2 * y;
        used += 1;
    }
    if used < 2 {
        return None;
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-12 {
        return None;
    }
    let sigma = (b1 * a22 - b2 * a12) / det;
    let kappa = (a11 * b2 - a12 * b1) / det;
    Some((sigma.max(0.0), kappa.max(0.0)))
}

pub fn predict(sigma: f64, kappa: f64, lambda: f64, n: f64) -> f64 {
    lambda * n / (1.0 + sigma * (n - 1.0) + kappa * n * (n - 1.0))
}

/// The thread count where throughput peaks, `sqrt((1 - sigma) / kappa)`.
pub fn peak(sigma: f64, kappa: f64) -> Option<f64> {
    if kappa <= 0.0 { None } else { Some(((1.0 - sigma) / kappa).sqrt()) }
}
