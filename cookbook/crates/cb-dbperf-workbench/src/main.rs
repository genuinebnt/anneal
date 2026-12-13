//! `cargo run --release -p cb-dbperf-workbench` (about 40 seconds). `... -- count <0..3>` runs one version once, for
//! `valgrind --tool=cachegrind`. `... -- ab [rounds]` compares versions over many processes with randomized memory layout on
//! two classes of core. `... -- profile <operator> [seconds]` loops one operator, for a profiler or counters.

use dbperf_workbench::ab;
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

/// The operators `profile` can loop, one at a time, so a profile or a counter reading belongs to one of them.
const OPERATORS: [&str; 6] = ["setup", "filter", "join-std", "join-flat", "aggregate", "fused"];

fn profile(operator: &str, seconds: f64) {
    let c = data::customers(N_CUST);
    let o = data::orders(N_ORDERS, &c);
    let (lo, hi) = (1000, 1900);
    let sel = select_day(&o, lo, hi);
    let flat = Flat::build(&c.rows);
    let map: std::collections::HashMap<u32, u8> = c.rows.iter().cloned().collect();
    let (regs, vals) = probe_flat(&o, &flat, &sel);
    let mut run: Box<dyn FnMut() -> usize + '_> = match operator {
        // Only the data is built: subtract this from the others.
        "setup" => Box::new(|| {
            std::thread::sleep(Duration::from_millis(1));
            0
        }),
        "filter" => Box::new(|| select_day(black_box(&o), lo, hi).len()),
        "join-std" => Box::new(|| sel.iter().filter_map(|&i| map.get(&black_box(&o).cust[i as usize]).map(|&r| (r, i))).count()),
        "join-flat" => Box::new(|| probe_flat(black_box(&o), &flat, &sel).0.len()),
        "aggregate" => Box::new(|| aggregate_array(black_box(&regs), &vals).len()),
        "fused" => Box::new(|| v3_fused(black_box(&o), &c, lo, hi).0.len()),
        _ => {
            eprintln!("unknown operator {operator}; one of {OPERATORS:?}");
            std::process::exit(2);
        }
    };
    let (start, mut runs) = (std::time::Instant::now(), 0u64);
    while start.elapsed().as_secs_f64() < seconds {
        black_box(run());
        runs += 1;
    }
    let ns = start.elapsed().as_nanos() as f64 / runs as f64;
    println!("{operator}: {runs} runs, {:.0} us each, {} selected rows, {} orders", ns / 1e3, sel.len(), o.day.len());
}

fn ab_report(rounds: usize) {
    let variants = [1usize, 2, 3];
    let exe = std::env::current_exe().expect("own path");
    let samples = ab::collect(&exe, &variants, rounds, 11).expect("samples");
    println!("== Layout-randomized A/B: {rounds} processes per version per class, {} orders, ms per query ==", ab::ORDERS);
    println!("{:<20} {:<32} {:>8} {:>8} {:>8}  cpus seen", "class", "version", "median", "p25", "p75");
    for (class, per_class) in samples.iter().enumerate() {
        for (v, s) in per_class.iter().enumerate() {
            let ns: Vec<f64> = s.iter().map(|x| x.ns).collect();
            let sm = summarize(&ns);
            let cpus: std::collections::BTreeSet<usize> = s.iter().flat_map(|x| x.cpus.iter().copied()).collect();
            let mut sorted = ns.clone();
            sorted.sort_by(f64::total_cmp);
            println!("{:<20} {:<32} {:>8.2} {:>8.2} {:>8.2}  {:?}", ab::CLASSES[class].name(), VARIANTS[variants[v]].0, sm.median / 1e6, sorted[sorted.len() / 4] / 1e6, sorted[sorted.len() * 3 / 4] / 1e6, cpus);
        }
    }
    println!("\n-- verdicts (rank test, 5% minimum effect)");
    for (class, per_class) in samples.iter().enumerate() {
        for (from, to) in [(0usize, 1usize), (1, 2)] {
            let ns = |v: usize| per_class[v].iter().map(|x| x.ns).collect::<Vec<f64>>();
            let e = Entry {
                hypothesis: format!("on {}", ab::CLASSES[class].name()),
                change: format!("{} -> {}", VARIANTS[variants[from]].0, VARIANTS[variants[to]].0),
                before: ns(from),
                after: ns(to),
            };
            println!("{}", e.line(0.05));
        }
    }
    println!("\n-- background over user-interactive, median of each version");
    for (v, &variant) in variants.iter().enumerate() {
        let median = |class: usize| summarize(&samples[class][v].iter().map(|x| x.ns).collect::<Vec<f64>>()).median;
        println!("{:<32} {:>6.1}x", VARIANTS[variant].0, median(1) / median(0));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("ab") => return ab_report(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30)),
        Some("ab-child") => {
            let (variant, pad) = (args[2].parse().expect("version"), args[4].parse().expect("padding"));
            return println!("{}", ab::child(variant, ab::class_of(&args[3]), pad));
        }
        Some("profile") => return profile(args.get(2).map_or("filter", |s| s), args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5.0)),
        _ => {}
    }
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
    println!("(on the x86 VM fused lost at 1% and 25% and won at 50% and 99%; timing alone does not say why: that needs branch-miss counters)");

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
