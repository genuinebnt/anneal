//! The whole story, in the order you would do it on a real problem. `cargo run --release -p cb-perf-measure`.
//! Sections: the machine, the clock, the workload measured, the profile by ablation, the counters, the fixes, the
//! regression gate, the load test that hides a stall, the assembly facts and the Cargo profiles.

use std::time::Duration;

use perf_measure::alloc::{CountingAlloc, measure};
use perf_measure::asm::{self, Options};
use perf_measure::counters::{self, Event};
use perf_measure::harness::{self, Config, bench};
use perf_measure::histogram::Histogram;
use perf_measure::openloop::{closed_loop, open_loop, spin_for};
use perf_measure::regression::{Verdict, compare};
use perf_measure::scanner::{VARIANTS, generate};
use perf_measure::stats::mann_whitney;
use perf_measure::{ablation, env, profiles, rusage};

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    heading("1. The machine");
    for f in env::probe() {
        println!("{:<24} {}{}", f.name, f.value, f.advice.map(|a| format!("   <- {a}")).unwrap_or_default());
    }
    println!("clock: {:.0} ns per reading, resolution {} ns", harness::timer_overhead_ns(), harness::timer_resolution_ns());
    if let Some(&last) = env::allowed_cpus().last() {
        match env::pin_to_cpu(last) {
            Ok(on) => println!("pinned the main thread to cpu {on}"),
            Err(e) => println!("not pinned: {e}"),
        }
    }

    heading("2. The workload, measured (log scanner, 200,000 lines)");
    let text = generate(200_000, 1, true);
    let (lines, mb) = (200_000.0, text.len() as f64 / 1e6);
    println!("input: {mb:.1} MB");
    let cfg = Config { warmup: Duration::from_millis(200), samples: 25, target_sample: Duration::from_millis(20) };
    let mut samples: Vec<Vec<f64>> = Vec::new();
    println!("{:<10} {:>10} {:>7} {:>9} {:>11} {:>10}", "variant", "ns/line", "noise", "MB/s", "allocs/line", "vs previous");
    for (i, (name, f)) in VARIANTS.iter().enumerate() {
        let m = bench(&cfg, || f(&text));
        let s = m.summary();
        let allocs = measure(|| f(&text)).1.allocs;
        let per_line: Vec<f64> = m.ns_per_iter.iter().map(|t| t / lines).collect();
        let vs = match i {
            0 => "baseline".to_string(),
            _ => {
                let r = mann_whitney(&samples[i - 1], &per_line);
                format!("{:.1}x (p={:.0e})", samples[i - 1].iter().sum::<f64>() / per_line.iter().sum::<f64>(), r.p.max(1e-99))
            }
        };
        println!("{name:<10} {:>10.1} {:>6.1}% {:>9.0} {:>11.2} {vs:>10}", s.median / lines, s.noise() * 100.0, mb / (s.median / 1e9), allocs as f64 / lines);
        samples.push(per_line);
    }

    heading("3. Where the time goes in the naive version (ablation)");
    println!("{:<26} {:>10} {:>12}", "stage", "cumulative", "this stage");
    for (name, cum, add) in ablation::profile(&text, &cfg) {
        println!("{name:<26} {cum:>8.1} ns {add:>9.1} ns");
    }

    heading("4. Hardware counters (naive vs skipping)");
    let events = [Event::Cycles, Event::Instructions, Event::BranchMisses, Event::CacheMisses];
    for (name, f) in [VARIANTS[0], VARIANTS[3]] {
        let c = counters::count(&events, || f(&text));
        if c.counts.is_empty() {
            println!("{name}: {}", c.missing.first().map(|m| m.to_string()).unwrap_or_default());
            continue;
        }
        let row: Vec<String> = c.counts.iter().map(|(e, v)| format!("{} {:.1}/line", e.name(), *v as f64 / lines)).collect();
        println!("{name}: {}  IPC {}", row.join(", "), c.ipc().map(|i| format!("{i:.2}")).unwrap_or("n/a".into()));
    }
    if let Some(u) = rusage::snapshot() {
        println!("process so far: {:.2}s user, {:.2}s system, {} minor faults, {} involuntary switches, peak {} MiB", u.user_secs, u.system_secs, u.minor_faults, u.involuntary_switches, u.max_rss_kib / 1024);
    }

    heading("5. A regression gate (is `bytes` really better than `borrowed`?)");
    let v = compare(&samples[1], &samples[2], 0.05, 0.01);
    println!("{v:?}");
    let same = compare(&samples[3], &samples[3], 0.05, 0.01);
    println!("comparing a run with itself: {same:?}");
    assert!(matches!(same, Verdict::Same { .. }));

    heading("6. A load test that hides a stall (1 ms interval, one 60 ms stall in 400 requests)");
    let server = |i: usize| {
        spin_for(Duration::from_micros(100));
        if i == 100 {
            std::thread::sleep(Duration::from_millis(60));
        }
    };
    let (c, o): (Histogram, Histogram) = (closed_loop(400, Duration::from_millis(1), server), open_loop(400, Duration::from_millis(1), server));
    println!("{:<14} {:>9} {:>9} {:>9}", "", "p50", "p99", "max");
    for (name, h) in [("closed loop", &c), ("open loop", &o)] {
        println!("{name:<14} {:>7.2}ms {:>7.2}ms {:>7.2}ms", h.quantile(0.5) as f64 / 1e6, h.quantile(0.99) as f64 / 1e6, h.max() as f64 / 1e6);
    }

    heading("7. Assembly facts (x86-64 or AArch64, whichever this machine is)");
    let src = "#[no_mangle] pub fn indexed(v: &[u32], n: usize) -> u32 { let mut s = 0u32; for i in 0..n { s = s.wrapping_add(v[i]); } s }\n#[no_mangle] pub fn gather(v: &[u32], idx: &[u32]) -> u32 { let mut s = 0u32; for &i in idx { s = s.wrapping_add(v[i as usize]); } s }\n#[no_mangle] pub fn iter(v: &[u32]) -> u32 { v.iter().fold(0u32, |a, &b| a.wrapping_add(b)) }";
    for name in ["indexed", "gather", "iter"] {
        match asm::facts_of(src, name, &Options::default()) {
            Ok(f) => println!("{name:<8} {:>3} instructions, bounds check: {:<5}, vector instructions: {}", f.instructions, f.bounds_check, f.simd),
            Err(e) => println!("{name}: {e}"),
        }
    }

    heading("8. Cargo profiles (builds six small programs; takes a few seconds)");
    match profiles::run_all(&profiles::PROFILES) {
        Ok(rs) => {
            println!("{:<34} {:>9} {:>10} {:>9}", "profile", "build", "binary", "run");
            for r in rs {
                println!("{:<34} {:>7.1}s {:>8} KB {:>7.0}ms", r.name, r.build_secs, r.binary_bytes / 1024, r.run_secs * 1e3);
            }
        }
        Err(e) => println!("could not build: {e}"),
    }
}
