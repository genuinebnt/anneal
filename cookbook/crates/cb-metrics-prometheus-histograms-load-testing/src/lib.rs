//! RECIPE 913 (dev_tools): a small metrics library with Prometheus text output, and a load-testing lab: coordinated omission, Little's law, M/M/c, the knee
//! LEVEL: advanced
//! Use in: instrumenting a service, reading dashboards correctly, and not being fooled by your own load test.   Run: cargo run --release -p cb-metrics-prometheus-histograms-load-testing
//! COMMON USES: Prometheus client libraries, HdrHistogram and DDSketch latency recording, wrk2 / k6 / Vegeta constant-rate load generation, capacity planning from queueing formulas.
//!
//! METRIC TYPES: COUNTER only goes up (a restart resets it to 0, which `rate` must handle). GAUGE goes both ways. HISTOGRAM counts
//! observations into buckets with upper bounds `le`; buckets are CUMULATIVE in the exposition, and because they are counters they
//! can be summed across instances, then turned into a quantile. A SUMMARY computes quantiles in the client: percentiles of
//! different instances CANNOT be averaged. The summary here is a log-bucketed sketch (the DDSketch idea): bucket i holds
//! (g^(i-1), g^i] with g = (1+a)/(1-a), so the reported value is within relative error `a` of the true quantile VALUE, and sketches merge.
//! A fixed-bucket histogram guarantees only the right BUCKET; interpolation inside it is a guess.
//! LABELS multiply: every distinct label set is a new time series. A user id as a label is an outage of your monitoring system, so
//! the registry caps series per metric and folds the excess into one `__overflow__` series (and counts it).
//! LOAD GENERATORS: CLOSED loop = N users, each waits for the reply before sending again: when the server stalls, the tester STOPS
//! SENDING, so the stall yields N bad samples instead of hundreds. That is COORDINATED OMISSION. OPEN loop = requests arrive on a
//! schedule regardless of replies, and latency is measured from the INTENDED send time. If you only have closed-loop data taken at
//! a fixed intended rate, HdrHistogram's correction back-fills: a sample v > interval also records v-i, v-2i, ...; it is an
//! ESTIMATE that assumes the missing requests would have waited out the same stall; it ignores the time the backlog takes to drain,
//! so it errs low (quantified and asserted below).
//! LIMITS: a scrape that runs during writes can show a `_sum` and a `_count` from slightly different moments. The series cap
//! limits how many label sets exist, not how long a label value is. `increase` misses a restart if the new value already passed
//! the old one.
//! QUEUEING: Little's law L = lambda x W holds for any stable system and any discipline. M/M/1: W = 1/(mu - lambda). M/M/c:
//! W = C/(c mu - lambda) + 1/mu with C the Erlang C probability of waiting. Latency explodes as utilisation -> 1.
//! Simulations below use a VIRTUAL clock in microseconds; arrivals and service times are seeded exponential draws.
//! Read: https://prometheus.io/docs/instrumenting/exposition_formats/ and https://prometheus.io/docs/practices/histograms/
//! Read: https://github.com/HdrHistogram/HdrHistogram and https://arxiv.org/abs/1908.10693 (DDSketch)
//!
//! TRY NEXT:
//!   - [S] Change `Sketch` accuracy from 1% to 5%. Predict how the bucket count changes, then print it.
//!   - [S] In `closed_loop` give the tester 100 users instead of 1. Predict whether coordinated omission goes away.
//!   - [M] Implement `histogram_quantile` over the SUM of two instances' bucket counters and show that averaging their two p99s gives a different (wrong) answer.
//!   - [M] Add a bounded server queue that rejects when full. How must Little's law be restated (which lambda)?
//!   - [A] PROJECT: put this registry behind an `axum` `/metrics` endpoint, drive it with an open-loop generator on tokio, and compare measured percentiles with the server's own histogram.

// Reading order: the instruments, then the registry and its text format, then the queues and load generators. The
// checks come last.
pub mod checks;
mod exposition; // the registry with a series cap, the text format and a strict parser
mod instruments; // counter, gauge, fixed-bucket histogram, log-bucketed sketch
mod queueing; // FCFS queues, Little's law, M/M/c, closed and open loop testers, the knee

pub use exposition::{Labels, Registry, expose_histogram, increase, parse_exposition};
pub use instruments::{Counter, Gauge, Histogram, Sketch};
pub use queueing::{Job, erlang_c, mmc_mean_sojourn, serve_fcfs};

/// The seeded generator (SplitMix64). Datasets, label values, arrivals and service times all draw from it.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in (0, 1].
    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }
    fn exponential(&mut self, mean: f64) -> f64 {
        -mean * self.unit().ln()
    }
}
