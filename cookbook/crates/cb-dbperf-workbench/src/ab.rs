//! An A/B comparison that does not trust one memory layout, run on a chosen kind of core.
//!
//! A change can look faster only because it moved something: the length of the environment shifts the stack, an allocation
//! made earlier shifts the heap (Mytkowicz and others, "Producing wrong data without doing anything obviously wrong").
//! So each sample is a new process with a random amount of environment padding and a random heap allocation before the data
//! is built, the versions are run in a random order, and the verdict is a rank test over the processes. Link order is not
//! randomized: that needs a rebuild per sample.
//!
//! On Apple silicon there is no pinning. A quality-of-service class is the hint available: the sample records which cpus it
//! was seen on.

use crate::data;
use crate::query::VARIANTS;
use perf_measure::env::{current_cpu, set_qos, Qos};
use perf_measure::rng::Rng;
use std::collections::BTreeSet;
use std::hint::black_box;
use std::process::Command;
use std::time::Instant;

pub const ORDERS: usize = 1_000_000;
pub const CUSTOMERS: usize = 100_000;
const RUNS: usize = 7;

pub const CLASSES: [Qos; 2] = [Qos::UserInteractive, Qos::Background];

#[derive(Debug, Clone)]
pub struct Sample {
    /// Median of the runs in one process, nanoseconds per query.
    pub ns: f64,
    pub cpus: BTreeSet<usize>,
}

/// The child process: one layout, one version, one class. Prints `ns cpu,cpu,...`.
pub fn child(variant: usize, qos: Option<Qos>, heap_pad: usize) -> String {
    if let Some(q) = qos {
        // Without macOS there is no class to set: the sample still runs.
        let _ = set_qos(q);
    }
    let _pad = black_box(vec![1u8; heap_pad]);
    let c = data::customers(CUSTOMERS);
    let o = data::orders(ORDERS, &c);
    let f = VARIANTS[variant].1;
    let mut times = [0.0; RUNS];
    let mut cpus = BTreeSet::new();
    for t in &mut times {
        let start = Instant::now();
        black_box(f(&o, &c, 1000, 1900).0);
        *t = start.elapsed().as_nanos() as f64;
        cpus.extend(current_cpu());
    }
    times.sort_by(f64::total_cmp);
    let cpus: Vec<String> = cpus.iter().map(|c| c.to_string()).collect();
    format!("{} {}", times[RUNS / 2], cpus.join(","))
}

pub fn parse(line: &str) -> Option<Sample> {
    let mut it = line.split_whitespace();
    let ns = it.next()?.parse().ok()?;
    let cpus = it.next().unwrap_or("").split(',').filter_map(|c| c.parse().ok()).collect();
    Some(Sample { ns, cpus })
}

pub fn class_of(name: &str) -> Option<Qos> {
    CLASSES.into_iter().find(|q| q.name() == name)
}

/// `rounds` processes of every version in `variants` under every class, in a random order within each round. Returns
/// `samples[class][position in variants]`.
pub fn collect(exe: &std::path::Path, variants: &[usize], rounds: usize, seed: u64) -> std::io::Result<Vec<Vec<Vec<Sample>>>> {
    let mut rng = Rng(seed);
    let mut samples = vec![vec![Vec::new(); variants.len()]; CLASSES.len()];
    for _ in 0..rounds {
        let mut jobs: Vec<(usize, usize)> = (0..CLASSES.len()).flat_map(|c| (0..variants.len()).map(move |v| (c, v))).collect();
        for i in (1..jobs.len()).rev() {
            jobs.swap(i, rng.below(i as u64 + 1) as usize);
        }
        for (class, v) in jobs {
            let out = Command::new(exe)
                .args(["ab-child", &variants[v].to_string(), CLASSES[class].name(), &rng.below(64 << 10).to_string()])
                .env("DBPERF_LAYOUT_PAD", "x".repeat(rng.below(4096) as usize))
                .output()?;
            let line = String::from_utf8_lossy(&out.stdout);
            let sample = parse(line.trim()).ok_or_else(|| std::io::Error::other(format!("child failed: {line} {}", String::from_utf8_lossy(&out.stderr))))?;
            samples[class][v].push(sample);
        }
    }
    Ok(samples)
}
