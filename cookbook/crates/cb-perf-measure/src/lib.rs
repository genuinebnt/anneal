//! Measure, find, fix, re-measure.
//!
//! The crate has two halves. The first is the instruments, each small enough to read in one sitting and each tested
//! against a known answer. The second is a workload (a log scanner) that you take through the loop with those instruments.
//!
//! | Module | What it gives you | Question it answers |
//! |---|---|---|
//! | [`stats`] | median, MAD, quantiles, outliers, rank test | Is this difference real or noise? |
//! | [`harness`] | calibration, warm-up, batches, `black_box` | How long does this take, per call? |
//! | [`regression`] | stored baselines and a significance-plus-size gate | Did this change make it slower? |
//! | [`histogram`] | log-linear latency histogram, back-filling | What do the slowest 1% of requests see? |
//! | [`openloop`] | closed-loop and open-loop load | Does my load test hide stalls? |
//! | [`counters`] | cycles, instructions, branch and cache misses | Why is it slow: compute, branches or memory? |
//! | [`rusage`] | page faults, context switches, peak memory | Is the kernel doing work on my behalf? |
//! | [`env`] | governor, turbo, SMT, load; core pinning | How far can I trust this machine? |
//! | [`alloc`] | per-thread allocation counts | How many times does the hot path allocate? |
//! | [`asm`] | compile source and read facts from one function | Did the compiler remove the check I wanted gone? |
//! | [`ablation`] | the same work in stages, subtracted | Where does the time go, without a profiler? |
//! | [`profiles`] | one program built under six Cargo profiles | What do `lto`, `strip`, `opt-level` and `panic` actually change? |
//! | [`scanner`] | the log scanner, four versions | What does each fix buy? |
//!
//! Run `cargo run --release -p cb-perf-measure` for the whole story and `cargo test --release -p cb-perf-measure` for the
//! checks. Timing tests assert a direction with a wide margin, never an exact figure; counts are asserted exactly.

pub mod ablation;
pub mod alloc;
pub mod asm;
pub mod counters;
pub mod env;
pub mod harness;
pub mod histogram;
pub mod openloop;
pub mod profiles;
pub mod regression;
pub mod rng;
pub mod rusage;
pub mod scanner;
pub mod stats;
