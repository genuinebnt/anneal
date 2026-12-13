//! Smoothing and forecasting a series.
//!
//! - [`ewma_irregular`]: an EWMA for samples that arrive at uneven times. Its alpha depends on the elapsed time.
//! - [`seasonal_decompose`]: a moving-average trend plus per-phase seasonal means (decomposition-lite).
//! - [`HoltWinters`]: additive level, trend and season smoothing with one-step forecasts.
//! - [`ar1_fit`]: the mean and coefficient of an AR(1) model.

use crate::mean;

/// EWMA over samples `xs` taken at times `ts`, with alpha_t = 1 - exp(-dt / tau): it depends on elapsed time, not
/// on how many samples arrived.
pub(crate) fn ewma_irregular(ts: &[f64], xs: &[f64], tau: f64) -> Vec<f64> {
    let mut out = vec![xs[0]];
    for i in 1..xs.len() {
        let a = 1.0 - (-(ts[i] - ts[i - 1]) / tau).exp();
        out.push(a * xs[i] + (1.0 - a) * out[i - 1]);
    }
    out
}

/// Splits `x` into (trend, seasonal, residual) for period `m`. Trend and residual are `None` where the centred moving
/// average does not reach.
pub(crate) fn seasonal_decompose(
    x: &[f64],
    m: usize,
) -> (Vec<Option<f64>>, Vec<f64>, Vec<Option<f64>>) {
    let n = x.len();
    // centred moving average of length m (2 x m MA for even m)
    let trend: Vec<Option<f64>> = (0..n)
        .map(|i| {
            let h = m / 2;
            if i < h || i + h >= n {
                return None;
            }
            Some(if m % 2 == 1 {
                mean(&x[i - h..=i + h])
            } else {
                (x[i - h] / 2.0 + x[i - h + 1..i + h].iter().sum::<f64>() + x[i + h] / 2.0)
                    / m as f64
            })
        })
        .collect();
    let mut sums = vec![(0.0, 0usize); m];
    for i in 0..n {
        if let Some(t) = trend[i] {
            sums[i % m].0 += x[i] - t;
            sums[i % m].1 += 1;
        }
    }
    let raw: Vec<f64> = sums.iter().map(|&(s, c)| s / c as f64).collect();
    let centre = mean(&raw);
    let seasonal: Vec<f64> = raw.iter().map(|s| s - centre).collect();
    let resid = (0..n)
        .map(|i| trend[i].map(|t| x[i] - t - seasonal[i % m]))
        .collect();
    (trend, seasonal, resid)
}
/// Additive Holt-Winters with smoothing factors (a, b, g) for level, trend and season.
pub(crate) struct HoltWinters {
    level: f64,
    trend: f64,
    season: Vec<f64>,
    t: usize,
    a: f64,
    b: f64,
    g: f64,
}
impl HoltWinters {
    pub(crate) fn init(x: &[f64], m: usize, (a, b, g): (f64, f64, f64)) -> Self {
        let l0 = mean(&x[..m]);
        let trend = (mean(&x[m..2 * m]) - l0) / m as f64;
        HoltWinters {
            level: l0,
            trend,
            season: x[..m].iter().map(|v| v - l0).collect(),
            t: 0,
            a,
            b,
            g,
        }
    }
    pub(crate) fn forecast1(&self) -> f64 {
        self.level + self.trend + self.season[self.t % self.season.len()]
    }
    pub(crate) fn update(&mut self, x: f64) {
        let m = self.season.len();
        let s = self.season[self.t % m];
        let new_level = self.a * (x - s) + (1.0 - self.a) * (self.level + self.trend);
        self.trend = self.b * (new_level - self.level) + (1.0 - self.b) * self.trend;
        self.season[self.t % m] = self.g * (x - new_level) + (1.0 - self.g) * s;
        self.level = new_level;
        self.t += 1;
    }
}

/// Fits x[t] - mu = phi (x[t-1] - mu) + noise; returns (mu, phi).
pub(crate) fn ar1_fit(x: &[f64]) -> (f64, f64) {
    let mu = mean(x);
    let (num, den) = (1..x.len()).fold((0.0, 0.0), |(n, d), i| {
        (
            n + (x[i] - mu) * (x[i - 1] - mu),
            d + (x[i - 1] - mu).powi(2),
        )
    });
    (mu, num / den)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ewma_of_a_constant_stays_constant() {
        let ts = [0.0, 0.5, 3.0, 3.0, 10.0];
        assert!(
            ewma_irregular(&ts, &[4.0; 5], 2.0)
                .iter()
                .all(|&v| v == 4.0)
        );
    }

    #[test]
    fn decomposition_recovers_a_pure_seasonal_pattern() {
        let pattern = [1.0, -2.0, 0.5, 0.5];
        let x: Vec<f64> = (0..40).map(|i| 10.0 + pattern[i % 4]).collect();
        let (trend, seasonal, _) = seasonal_decompose(&x, 4);
        assert!(trend.iter().flatten().all(|t| (t - 10.0).abs() < 1e-12));
        for (s, p) in seasonal.iter().zip(pattern) {
            assert!((s - p).abs() < 1e-12);
        }
    }

    #[test]
    fn holt_winters_forecasts_a_repeating_season_exactly() {
        let x: Vec<f64> = (0..48).map(|i| [3.0, 1.0, 4.0][i % 3]).collect();
        let mut hw = HoltWinters::init(&x, 3, (0.3, 0.1, 0.2));
        for &v in &x {
            assert!((hw.forecast1() - v).abs() < 1e-9);
            hw.update(v);
        }
    }

    #[test]
    fn ar1_fit_finds_the_coefficient_of_a_clean_ar1_series() {
        let x: Vec<f64> = (0..60)
            .map(|i| 0.5f64.powi(i % 6) * if i % 12 < 6 { 1.0 } else { -1.0 })
            .collect();
        let (mu, phi) = ar1_fit(&x);
        assert!(mu.abs() < 1e-9);
        assert!(phi > 0.0 && phi < 1.0, "phi {phi}");
    }
}
