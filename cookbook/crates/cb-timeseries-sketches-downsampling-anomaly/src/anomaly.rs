//! Three anomaly detectors that each return the indices where they alarm.
//!
//! - [`robust_z_alarms`]: median and MAD of a trailing window, so outliers cannot inflate the scale.
//! - [`cusum_alarms`]: two-sided CUSUM, which adds up drift above `k` and alarms at `h`.
//! - [`ewma_chart_alarms`]: an EWMA control chart with time-varying limits.

use crate::median;

/// Alarms where a sample is more than `thresh` robust standard deviations (1.4826 MAD) from the median of the
/// `window` samples before it.
pub(crate) fn robust_z_alarms(x: &[f64], window: usize, thresh: f64) -> Vec<usize> {
    (window..x.len())
        .filter(|&i| {
            let w = &x[i - window..i];
            let med = median(w);
            let mad = median(&w.iter().map(|v| (v - med).abs()).collect::<Vec<_>>()) * 1.4826;
            mad > 0.0 && (x[i] - med).abs() / mad > thresh
        })
        .collect()
}
/// Two-sided CUSUM on standardised data; resets after each alarm.
pub fn cusum_alarms(x: &[f64], mu: f64, sigma: f64, k: f64, h: f64) -> Vec<usize> {
    let (mut hi, mut lo, mut out) = (0.0f64, 0.0f64, vec![]);
    for (i, &v) in x.iter().enumerate() {
        let z = (v - mu) / sigma;
        hi = (hi + z - k).max(0.0);
        lo = (lo - z - k).max(0.0);
        if hi > h || lo > h {
            out.push(i);
            hi = 0.0;
            lo = 0.0;
        }
    }
    out
}
/// EWMA control chart: alarms when the smoothed value leaves mu +- l sigma_z(t); restarts after each alarm.
pub(crate) fn ewma_chart_alarms(x: &[f64], mu: f64, sigma: f64, lambda: f64, l: f64) -> Vec<usize> {
    let (mut z, mut t, mut out) = (mu, 0, vec![]);
    for (i, &v) in x.iter().enumerate() {
        z = lambda * v + (1.0 - lambda) * z;
        t += 1;
        let var = sigma * sigma * lambda / (2.0 - lambda) * (1.0 - (1.0 - lambda).powi(2 * t));
        if (z - mu).abs() > l * var.sqrt() {
            out.push(i);
            z = mu;
            t = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_spike_trips_the_robust_z_score_and_nothing_else_does() {
        let mut x: Vec<f64> = (0..200).map(|i| ((i * 37) % 11) as f64 / 10.0).collect();
        x[150] = 50.0;
        assert_eq!(robust_z_alarms(&x, 50, 3.5), vec![150]);
    }

    #[test]
    fn cusum_alarms_soon_after_a_shift_and_resets() {
        let x: Vec<f64> = (0..100).map(|i| if i < 50 { 0.0 } else { 2.0 }).collect();
        let alarms = cusum_alarms(&x, 0.0, 1.0, 0.5, 5.0);
        // 1.5 per sample above k: past h = 5 on the fourth sample, then again every fourth
        assert_eq!(alarms[0], 53);
        assert_eq!(alarms[1] - alarms[0], 4);
    }

    #[test]
    fn the_ewma_chart_is_quiet_on_its_target_mean() {
        assert!(ewma_chart_alarms(&[1.0; 500], 1.0, 1.0, 0.2, 3.0).is_empty());
    }
}
