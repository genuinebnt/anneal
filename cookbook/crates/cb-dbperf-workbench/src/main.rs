//! `cargo run --release -p cb-dbperf-workbench` (about 40 seconds). `... -- count <0..3>` runs one version once, for
//! `valgrind --tool=cachegrind`.

use dbperf_workbench::counts;
use dbperf_workbench::data;
use dbperf_workbench::lookup::*;
use dbperf_workbench::notebook::Entry;
use dbperf_workbench::query::*;
use perf_measure::harness::{bench, Config};
use perf_measure::stats::summarize;
use std::hint::black_box;
use std::time::Duration;

const N_ORDERS: usize = 2_000_000;
const N_CUST: usize = 100_000;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let c = data::customers(N_CUST);
    let o = data::orders(N_ORDERS, &c);
    let (lo, hi) = (1000, 1900);
    if args.get(1).map(String::as_str) == Some("count") {
        let (c, o) = (data::customers(20_000), data::orders(100_000, &data::customers(20_000)));
        let v: usize = args[2].parse().unwrap();
        if v < VARIANTS.len() {
            black_box((VARIANTS[v].1)(&o, &c, lo, hi));
        } // else: only build the data, so its cost can be subtracted
        return;
    }
    let cfg = Config { warmup: Duration::from_millis(200), samples: 20, target_sample: Duration::from_millis(50) };
    let want = oracle(&o, &c, lo, hi);

    println!("== 1. Where the time goes, per stage (microseconds, one run each, median of 9) ==");
    println!("{:<34} {:>9} {:>9} {:>9} {:>9} {:>9}", "version", "filter", "join", "aggregate", "fused", "total");
    for (name, f) in VARIANTS {
        let mut runs: Vec<Stages> = (0..9)
            .map(|_| {
                let (out, st) = f(&o, &c, lo, hi);
                assert_eq!(out, want, "{name} disagrees with the oracle");
                st
            })
            .collect();
        runs.sort_by(|a, b| a.total().partial_cmp(&b.total()).unwrap());
        let m = runs[4];
        println!("{:<34} {:>9.0} {:>9.0} {:>9.0} {:>9.0} {:>9.0}", name, m.filter / 1e3, m.join / 1e3, m.aggregate / 1e3, m.fused / 1e3, m.total() / 1e3);
    }

    println!("\n== 2. The notebook: one change at a time, decided by a rank test (min effect 5%) ==");
    let samples: Vec<Vec<f64>> = VARIANTS.iter().map(|(_, f)| bench(&cfg, || f(&o, &c, lo, hi).0).ns_per_iter).collect();
    let steps = [
        ("the row store reads 64 bytes to test a 4-byte day", "rows -> columns + selection vector (v0 -> v1)"),
        ("SipHash and a general table cost more than the join needs", "std HashMap -> flat table, multiply hash (v1 -> v2)"),
        ("intermediate vectors are written and read back", "fuse filter, probe and aggregate (v2 -> v3)"),
    ];
    for (i, (h, ch)) in steps.iter().enumerate() {
        let e = Entry { hypothesis: h.to_string(), change: ch.to_string(), before: samples[i].clone(), after: samples[i + 1].clone() };
        println!("{}", e.line(0.05));
    }
    let (a, b) = (summarize(&samples[0]), summarize(&samples[3]));
    println!("total: {:.1} ms -> {:.1} ms, {:.1}x", a.median / 1e6, b.median / 1e6, a.median / b.median);

    println!("\n== 3. Instruction counts (cachegrind), 100,000 orders; no time, so stable on a noisy machine ==");
    if counts::valgrind_available() {
        let exe = std::env::current_exe().unwrap();
        let base = counts::instructions(&exe, &["count", "9"]).unwrap_or(0);
        println!("{:<34} {:>14} (data generation, subtracted below)", "baseline", base);
        for (i, (name, _)) in VARIANTS.iter().enumerate() {
            match counts::instructions(&exe, &["count", &i.to_string()]) {
                Some(n) => println!("{:<34} {:>14} instructions for the query", name, n.saturating_sub(base)),
                None => println!("{:<34} (cachegrind gave no count)", name),
            }
        }
        println!("(compare the ratios with table 1: instruction counts miss cache and branch costs)");
    } else {
        println!("valgrind is not installed: skipped");
    }

    println!("\n== 3b. Fusing, by selectivity: it lost above, and the answer depends on how many rows pass (ms per query) ==");
    println!("{:>12} {:>14} {:>14}", "selectivity", "v2 (vectors)", "v3 (fused)");
    for (label, lo2, hi2) in [("1%", 0u32, 36u32), ("25%", 0, 912), ("50%", 0, 1825), ("99%", 0, 3614)] {
        let t2 = bench(&cfg, || v2_flat_join(&o, &c, lo2, hi2).0);
        let t3 = bench(&cfg, || v3_fused(&o, &c, lo2, hi2).0);
        println!("{:>12} {:>14.2} {:>14.2}", label, summarize(&t2.ns_per_iter).median / 1e6, summarize(&t3.ns_per_iter).median / 1e6);
    }
    println!("(fused loses at 1% and 25% and wins at 50% and 99%; the cause is not shown by timing alone: a branch-miss counter on the M4 or a Linux host with counters would say)");

    println!("\n== 4. Point lookups: closed loop against open loop at 1 lookup per 2 us ==");
    let kv = SortedKv::new(4_000_000);
    let closed = closed_loop_latency(&kv, 200_000);
    let open = open_loop_latency(&kv, 200_000, Duration::from_micros(2));
    println!("{:<12} {:>8} {:>8} {:>8} {:>10}", "", "p50 ns", "p99 ns", "p99.9 ns", "max ns");
    for (n, h) in [("closed", &closed), ("open", &open)] {
        println!("{:<12} {:>8} {:>8} {:>8} {:>10}", n, h.quantile(0.5), h.quantile(0.99), h.quantile(0.999), h.max());
    }
    println!("(binary search over 4M keys is memory bound: the tail is cache misses, not the mean)");
}
