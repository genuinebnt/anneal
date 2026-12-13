//! `cargo run --release -p cb-dbperf-capstone` (about 1 minute). With `-- matrix` it prints one line for the build-flag table.

use dbperf_capstone::*;
use dbperf_workbench::data;
use dbperf_workbench::notebook::Entry;
use dbperf_workbench::query::*;
use perf_measure::harness::{bench, Config};
use perf_measure::stats::summarize;
use std::hint::black_box;
use std::time::Duration;

const N_ORDERS: usize = 2_000_000;
const N_CUST: usize = 100_000;

fn main() {
    let matrix = std::env::args().any(|a| a == "matrix");
    let c = data::customers(N_CUST);
    let o = data::orders(N_ORDERS, &c);
    let (lo, hi) = (1000, 1900);
    let want = oracle(&o, &c, lo, hi);
    let cfg = Config { warmup: Duration::from_millis(150), samples: if matrix { 15 } else { 21 }, target_sample: Duration::from_millis(60) };

    type F<'a> = Box<dyn Fn() -> Out + 'a>;
    let steps: Vec<(&str, F)> = vec![
        ("v0 rows + std maps", Box::new(|| v0_rows_std(&o, &c, lo, hi).0)),
        ("v1 columns + selection vector", Box::new(|| v1_columns(&o, &c, lo, hi).0)),
        ("v2 flat hash join", Box::new(|| v2_flat_join(&o, &c, lo, hi).0)),
        ("v3 fused loop, branches", Box::new(|| v3_fused(&o, &c, lo, hi).0)),
        ("e3 direct-array join", Box::new(|| e3_direct_join(&o, &c, lo, hi))),
        ("e4b one pass, with branches", Box::new(|| e4b_branchy(&o, &c, lo, hi))),
        ("e4 one predicated pass", Box::new(|| e4_predicated(&o, &c, lo, hi))),
        ("e5 four threads", Box::new(|| e5_parallel(&o, &c, lo, hi, 4, 1 << 16))),
    ];
    for (name, f) in &steps {
        assert_eq!(f(), want, "{name} differs from the oracle");
    }
    let samples: Vec<Vec<f64>> = steps.iter().map(|(_, f)| bench(&cfg, || black_box(f())).ns_per_iter).collect();
    if matrix {
        let m = |i: usize| summarize(&samples[i]).median / N_ORDERS as f64;
        println!("e3 {:.2}  e4 {:.2}  e5 {:.2}  (ns per order row)", m(4), m(6), m(7));
        return;
    }

    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    println!("== The ladder: {N_ORDERS} orders, {N_CUST} customers, {cpus} cpus. ns per order row (median of {} samples) ==", cfg.samples);
    println!("{:<32} {:>9} {:>9} {:>9}", "version", "ns/row", "vs v0", "noise");
    let base = summarize(&samples[0]).median;
    for ((name, _), s) in steps.iter().zip(&samples) {
        let sm = summarize(s);
        println!("{:<32} {:>9.2} {:>8.1}x {:>8.1}%", name, sm.median / N_ORDERS as f64, base / sm.median, sm.noise() * 100.0);
    }

    println!("\n== Notebook: keep a change only if a rank test and a 5% minimum effect say so ==");
    let log = [
        (0usize, 1usize, "a row store drags 64 bytes per row through the cache for 4 used", "rows -> columns, selection vector"),
        (1, 2, "SipHash and a general table dominate the join", "std HashMap -> flat open addressing"),
        (2, 3, "fusing the stages saves the intermediate vectors", "three stages -> one fused loop"),
        (2, 4, "customer ids are bounded, so one array load replaces the hash", "flat hash -> direct array (E3)"),
        (4, 5, "is fusing itself the problem? fuse over the direct array and keep the ifs: if this is slow, fusing loses", "E3 -> one pass with branches (E4b, ablation)"),
        (5, 6, "about 25 percent of days pass the filter in random order, so the filter branch is unpredictable: multiply it in instead", "branches -> predicated single pass (E4)"),
        (6, 7, "the pass is independent per row, so 4 cores should give up to 4x", "1 -> 4 threads, morsels of 65,536 (E5)"),
    ];
    for (b, a, why, change) in log {
        let e = Entry { hypothesis: why.into(), change: change.into(), before: samples[b].clone(), after: samples[a].clone() };
        println!("{}", e.line(0.05));
    }

    println!("\n== Threads for E5 (morsels of 65,536 rows): ns per order row ==");
    println!("{:>8} {:>9} {:>9}", "threads", "ns/row", "vs 1");
    let mut one = 0.0;
    // 10 and 12 only where there are that many cores (the M4 Pro has 8 fast and 4 slow).
    for t in [1usize, 2, 4, 8, 10, 12].into_iter().filter(|&t| t <= 8 || t <= cpus) {
        let s = summarize(&bench(&cfg, || black_box(e5_parallel(&o, &c, lo, hi, t, 1 << 16))).ns_per_iter).median / N_ORDERS as f64;
        if t == 1 {
            one = s;
        }
        println!("{:>8} {:>9.2} {:>8.2}x", t, s, one / s);
    }
}
