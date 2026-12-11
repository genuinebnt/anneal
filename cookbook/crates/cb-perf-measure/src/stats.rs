//! Statistics for timing samples: what to report, how to spot outliers, and a test that says whether two sets of
//! samples really differ.
//!
//! Timings are not normally distributed. They have a hard floor (the fastest the code can go), a long right tail
//! (interrupts, cache misses, a neighbour on the same core) and clumps (frequency steps). So the **median** and the
//! **MAD** (median absolute deviation) describe them better than the mean and the standard deviation, and the
//! comparison uses a rank test (Mann-Whitney U) that makes no claim about the shape.

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub median: f64,
    pub mean: f64,
    /// Median absolute deviation, scaled by 1.4826 so that it estimates the standard deviation of a normal sample.
    pub mad: f64,
    pub stddev: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
    /// Samples further than 3 scaled MADs from the median.
    pub outliers: usize,
}

impl Summary {
    /// MAD as a fraction of the median: under about 1% the machine is quiet, over 5% do not trust a small difference.
    pub fn noise(&self) -> f64 {
        if self.median == 0.0 { 0.0 } else { self.mad / self.median }
    }
}

/// The `q` quantile (0..=1) of an already sorted slice, by linear interpolation between neighbours.
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    assert!(!sorted.is_empty() && (0.0..=1.0).contains(&q));
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

pub fn summarize(samples: &[f64]) -> Summary {
    assert!(!samples.is_empty(), "no samples");
    let mut s = samples.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).expect("NaN sample"));
    let n = s.len();
    let median = quantile(&s, 0.5);
    let mean = s.iter().sum::<f64>() / n as f64;
    let var = if n > 1 { s.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64 } else { 0.0 };
    let mut dev: Vec<f64> = s.iter().map(|x| (x - median).abs()).collect();
    dev.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mad = 1.4826 * quantile(&dev, 0.5);
    // When more than half the samples are identical the MAD is 0 and flags everything that differs. Fall back to the mean
    // absolute deviation (scaled by 1.2533 to estimate a standard deviation), which is not zero unless all samples are equal.
    let scale = if mad > 0.0 { mad } else { 1.2533 * dev.iter().sum::<f64>() / n as f64 };
    let outliers = if scale == 0.0 { 0 } else { s.iter().filter(|x| (**x - median).abs() > 3.0 * scale).count() };
    Summary {
        n,
        min: s[0],
        median,
        mean,
        mad,
        stddev: var.sqrt(),
        p90: quantile(&s, 0.90),
        p99: quantile(&s, 0.99),
        max: s[n - 1],
        outliers,
    }
}

/// The standard normal CDF (Abramowitz and Stegun 7.1.26 for erf; absolute error under 1.5e-7).
pub fn normal_cdf(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t * (0.254_829_592 + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erf = 1.0 - poly * (-x * x).exp();
    if z >= 0.0 { 0.5 * (1.0 + erf) } else { 0.5 * (1.0 - erf) }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankTest {
    /// U statistic of the first sample: how many pairs (a, b) have a < b, counting ties as half.
    pub u: f64,
    /// Probability that a random draw from `a` is smaller than a random draw from `b`.
    pub prob_a_smaller: f64,
    /// Two-sided p-value from the normal approximation with tie correction (use with at least 8 samples each).
    pub p: f64,
}

/// Mann-Whitney U test: are `a` and `b` drawn from the same distribution?
pub fn mann_whitney(a: &[f64], b: &[f64]) -> RankTest {
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    assert!(n1 > 0.0 && n2 > 0.0);
    let mut all: Vec<(f64, bool)> = a.iter().map(|&x| (x, true)).chain(b.iter().map(|&x| (x, false))).collect();
    all.sort_by(|x, y| x.0.partial_cmp(&y.0).expect("NaN sample"));
    let n = all.len();
    let (mut rank_sum_a, mut tie_term) = (0.0, 0.0);
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j < n && all[j].0 == all[i].0 {
            j += 1;
        }
        let avg_rank = (i + 1 + j) as f64 / 2.0; // ranks are 1-based: i+1 ..= j
        let t = (j - i) as f64;
        tie_term += t * t * t - t;
        rank_sum_a += all[i..j].iter().filter(|x| x.1).count() as f64 * avg_rank;
        i = j;
    }
    let u_a_greater = rank_sum_a - n1 * (n1 + 1.0) / 2.0; // pairs where a > b
    let u = n1 * n2 - u_a_greater; // pairs where a < b
    let mean = n1 * n2 / 2.0;
    let nn = n1 + n2;
    let var = n1 * n2 / 12.0 * ((nn + 1.0) - tie_term / (nn * (nn - 1.0)));
    let p = if var <= 0.0 { 1.0 } else { (2.0 * (1.0 - normal_cdf((u - mean).abs() / var.sqrt()))).min(1.0) };
    RankTest { u, prob_a_smaller: u / (n1 * n2), p }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_interpolate() {
        let s = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(quantile(&s, 0.0), 1.0);
        assert_eq!(quantile(&s, 1.0), 4.0);
        assert_eq!(quantile(&s, 0.5), 2.5);
        assert!((quantile(&s, 0.9) - 3.7).abs() < 1e-12);
        assert_eq!(quantile(&[7.0], 0.99), 7.0);
    }

    #[test]
    fn summary_of_a_known_sample() {
        let s = summarize(&[10.0, 11.0, 12.0, 13.0, 14.0]);
        assert_eq!((s.n, s.min, s.median, s.mean, s.max), (5, 10.0, 12.0, 12.0, 14.0));
        // deviations 2,1,0,1,2 -> median 1 -> scaled 1.4826
        assert!((s.mad - 1.4826).abs() < 1e-9);
        assert!((s.stddev - 2.5f64.sqrt()).abs() < 1e-12);
        assert_eq!(s.outliers, 0);
    }

    #[test]
    fn one_slow_sample_moves_the_mean_not_the_median() {
        let mut v = vec![100.0; 49];
        v.extend((0..49).map(|i| 100.0 + (i % 3) as f64));
        v.push(10_000.0);
        let s = summarize(&v);
        assert!(s.median < 102.0);
        assert!(s.mean > 190.0, "mean {}", s.mean);
        assert_eq!(s.outliers, 1);
        assert_eq!(s.max, 10_000.0);
    }

    #[test]
    fn normal_cdf_matches_tables() {
        assert!((normal_cdf(0.0) - 0.5).abs() < 1e-7);
        assert!((normal_cdf(1.96) - 0.975).abs() < 1e-4);
        assert!((normal_cdf(-1.0) - 0.158_655).abs() < 1e-5);
    }

    #[test]
    fn rank_test_known_small_case() {
        // a = 1,2,3 ; b = 4,5,6 : every a is smaller than every b, so U = 9 of 9 pairs.
        let r = mann_whitney(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]);
        assert_eq!(r.u, 9.0);
        assert_eq!(r.prob_a_smaller, 1.0);
        // z = (9 - 4.5) / sqrt(3*3*7/12) = 4.5/2.2913 = 1.964 -> p about 0.0495
        assert!((r.p - 0.0495).abs() < 0.002, "p {}", r.p);
    }

    #[test]
    fn rank_test_counts_ties_as_half() {
        let r = mann_whitney(&[1.0, 1.0], &[1.0, 1.0]);
        assert_eq!(r.u, 2.0);
        assert_eq!(r.prob_a_smaller, 0.5);
        assert_eq!(r.p, 1.0);
    }

    #[test]
    fn rank_test_separates_shifted_noise_and_accepts_identical_noise() {
        let mut rng = crate::rng::Rng(7);
        let mut draw = |base: f64| (0..60).map(|_| base + (rng.below(1000) as f64) / 100.0).collect::<Vec<_>>();
        let (a, b, c) = (draw(100.0), draw(100.0), draw(103.0));
        assert!(mann_whitney(&a, &b).p > 0.05, "same distribution flagged");
        let shifted = mann_whitney(&a, &c);
        assert!(shifted.p < 1e-4 && shifted.prob_a_smaller > 0.7);
    }

    /// Swapping the samples mirrors U and leaves p alone: a property that catches a sign or rank-sum slip.
    #[test]
    fn rank_test_is_symmetric() {
        let mut rng = crate::rng::Rng(99);
        for _ in 0..200 {
            let a: Vec<f64> = (0..1 + rng.below(20)).map(|_| rng.below(15) as f64).collect();
            let b: Vec<f64> = (0..1 + rng.below(20)).map(|_| rng.below(15) as f64).collect();
            let (x, y) = (mann_whitney(&a, &b), mann_whitney(&b, &a));
            assert!((x.u + y.u - (a.len() * b.len()) as f64).abs() < 1e-9);
            assert!((x.p - y.p).abs() < 1e-9);
            // Brute force U.
            let mut u = 0.0;
            for p in &a {
                for q in &b {
                    u += if p < q { 1.0 } else if p == q { 0.5 } else { 0.0 };
                }
            }
            assert!((x.u - u).abs() < 1e-9, "{a:?} {b:?}");
        }
    }
}
