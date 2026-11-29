//! RECIPE 864 (database): analytics on sample streams: LTTB / min-max downsampling, DDSketch and t-digest quantiles, irregular EWMA, Holt-Winters, anomaly detectors, change points, forecasting.
//! LEVEL: advanced
//! Use in: the analysis layer on top of a time-series store: chart rendering, latency percentiles, alerting, capacity forecasts.   Run: cargo run --release -p cb-timeseries-sketches-downsampling-anomaly
//! COMMON USES: LTTB in Grafana-style chart panels; DDSketch in Datadog's agent and OpenTelemetry exponential histograms (same log-bucket idea); t-digest in Elasticsearch,
//! Prometheus-adjacent tools and many OLAP engines; CUSUM/EWMA control charts in SPC and alerting; PELT in the `ruptures` library; Holt-Winters in RRDtool and older Graphite/Grafana forecasts.
//! Course: CMU 15-445/721 (approximate queries and sketches); time-series talks (downsampling for dashboards).
//!
//! WHAT/HOW, section by section (each is verified, then printed as a table):
//! * DOWNSAMPLING FOR CHARTS: LTTB (Largest Triangle Three Buckets) keeps first and last point and, per bucket, the point forming the largest triangle with the
//!   previously chosen point and the AVERAGE of the next bucket: it preserves visual shape. MIN/MAX-per-bucket keeps both extremes of every bucket (<= 2 points
//!   per bucket), so the tallest spike of a bucket can never disappear (a second one in the same bucket can); asserted: global and per-bucket extrema survive. Error = linear-interpolation reconstruction vs the original.
//!   WHAT LTTB DOES NOT PROMISE: it does not minimise reconstruction error. The triangle's third corners (previous pick, next-bucket average) are fixed while a bucket
//!   is scanned, so area = 1/2 * |their x distance| * |candidate's vertical distance from the chord between them|: LTTB picks the point FARTHEST from that chord.
//!   On white noise those are the outliers, so its mean error is clearly WORSE than blind every-nth decimation (asserted, as the counterexample). What it buys is
//!   shape: the drawn line fills much more of each column's true [min, max] range ("envelope" column in the table; asserted on the noisy shapes). Asserted exactly:
//!   every pick is the farthest-from-chord point of its bucket (separate formula as oracle), and a lone spike on a flat line is always kept.
//! * DDSKETCH: log-spaced buckets with ratio gamma = (1+a)/(1-a); a value goes to bucket ceil(log_gamma x) and the bucket answers 2 gamma^i/(gamma+1), which is within
//!   RELATIVE error a of every value in it. Hence any quantile is within a (asserted against exact quantiles). Sketches MERGE by adding bucket counts, so shards combine exactly.
//!   Negative values use a mirrored store; zeros a counter; a bucket cap collapses the lowest buckets: a quantile stays
//!   accurate only while it is within `cap` bucket indices of the maximum (asserted both ways).
//! * T-DIGEST: centroids (mean, weight) whose allowed size shrinks toward the tails by the scale function k(q) = delta/(2 pi) asin(2q-1) (a cluster may span at most one
//!   unit of k), so tail quantiles are very accurate in RANK error; merge = concatenate centroids and recompress. Asserted: bounded rank error and centroid count.
//! * EWMA with irregular spacing: alpha_t = 1 - exp(-dt / tau), so the filter depends on elapsed time, not on how many samples arrived (asserted: step response is
//!   independent of how the interval is split; zero-gap samples are no-ops; regular spacing reduces to the textbook recursion).
//! * DECOMPOSITION-LITE and HOLT-WINTERS (additive): moving-average trend + per-phase seasonal means; level/trend/season smoothing with one-step forecasts.
//! * ANOMALIES: robust z-score (median and MAD of a trailing window, so outliers cannot inflate the scale), CUSUM (accumulates drift above k, alarms at h) and an EWMA
//!   control chart. Measured by simulation: false alarms per sample on null noise and detection delay after injected mean shifts, with asserted bounds.
//! * CHANGE POINTS: PELT (optimal partitioning with pruning, exact for an additive cost such as L2) checked against the O(n^2) dynamic program; binary segmentation as the
//!   greedy baseline; a penalty ~ sigma^2 ln n decides how much gain a split must bring.
//! * FORECASTING: AR(1), seasonal-naive, naive and Holt-Winters compared by MAE on series where each should (and should not) win.
//!
//! Read: Steinarsson, "Downsampling Time Series for Visual Representation" (MSc thesis, University of Iceland, 2013; the LTTB source; link not reachable by curl here, cited by title)
//! Read: Masson, Rim, Lee, "DDSketch: A Fast and Fully-Mergeable Quantile Sketch with Relative-Error Guarantees", VLDB 2019  https://www.vldb.org/pvldb/vol12/p2195-masson.pdf
//! Read: Dunning and Ertl, "Computing Extremely Accurate Quantiles Using t-Digests"  https://github.com/tdunning/t-digest/blob/main/docs/t-digest-paper/histo.pdf
//! Read: Killick, Fearnhead, Eckley, "Optimal detection of changepoints with a linear computational cost" (PELT), JASA 2012 (cited by title)
//! Read: Page (1954) CUSUM and Roberts (1959) EWMA control charts; Hyndman and Athanasopoulos, "Forecasting: Principles and Practice" (cited by title)
//!
//! TRY NEXT:
//!   - [S] Run the DDSketch tests with `alpha = 0.05` and then `0.001`. Predict the bucket count for the lognormal data in each case, then print `buckets()` to check.
//!   - [S] In `lttb`, choose the candidate CLOSEST to the chord instead of farthest from it. Predict which way "mean err" and "envelope" move on the noise rows, then
//!     measure (the optimality assertion will fail, as it should: comment it out for the experiment).
//!   - [M] Add `TDigest::cdf(x)` and use it to build a two-sample comparison (max CDF gap) that flags a latency distribution shift between two shards' merged digests.
//!   - [M] Make CUSUM self-calibrating: estimate mu0 and sigma from the first 100 samples with the median/MAD functions here, and measure how the false-alarm rate changes
//!     when the calibration window itself contains a spike.
//!   - [A] PROJECT: use the `downsample` output of the `tsm_time_series_engine` recipe as detector input and `stream_processing_windows` to run the CUSUM detector per
//!     tumbling window with checkpointed detector state; assert exactly-once alarms across a restart.

// Reading order: the techniques in the order of the header, then the checks that prove them. Each technique is one
// module and uses nothing but the three small statistics below. The checks, with their seeded data and printed tables,
// are in checks/.
mod anomaly; // robust z-score, CUSUM and EWMA control chart
mod changepoint; // PELT, the quadratic dynamic program and binary segmentation
pub mod checks;
mod ddsketch; // log-bucket quantiles with a relative error bound
mod downsample; // LTTB, min/max per bucket, every-nth
mod smoothing; // irregular EWMA, decomposition-lite, Holt-Winters, AR(1)
mod tdigest; // centroid quantiles with a small rank error

pub use anomaly::cusum_alarms;
pub use changepoint::pelt;
pub use ddsketch::DdSketch;
pub use downsample::{lttb, minmax};
pub use tdigest::TDigest;

/// The median of `v` (the mean of the two middle values for an even length).
pub fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}
/// The arithmetic mean of `v`.
pub fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}
/// The mean absolute error between two series of the same length.
fn mae(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.len() as f64
}
