//! `cargo run --release -p cb-dbperf-node-layout` (about 60 seconds).

use dbperf_node_layout::search::*;
use dbperf_node_layout::strpage::*;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::hint::black_box;
use std::time::Duration;

fn ns_per_query(cfg: &Config, qs: &[u32], mut f: impl FnMut(u32) -> Option<u32>, dependent: bool) -> f64 {
    let zero = black_box(0u32);
    let m = bench(cfg, || {
        let mut prev = None;
        let mut acc = 0u64;
        for &q in qs {
            let x = if dependent { chain(q, prev, zero) } else { q };
            prev = f(x);
            acc = acc.wrapping_add(prev.unwrap_or(0) as u64);
        }
        acc
    });
    summarize(&m.ns_per_iter).median / qs.len() as f64
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 12, target_sample: Duration::from_millis(30) };
    println!("avx2 detected: {}", std::is_x86_feature_detected!("avx2"));
    for dependent in [false, true] {
        println!(
            "\n== {} ns per lookup, {} ==",
            if dependent { "Latency:" } else { "Throughput:" },
            if dependent { "each query waits for the last answer" } else { "queries are independent" }
        );
        println!("{:>12} {:>9} {:>11} {:>11} {:>9} {:>13} {:>10} {:>11}", "keys (size)", "std", "branchless", "unchecked", "eytz.", "eytz.+prefetch", "stree", "stree+avx2");
        for exp in [10u32, 14, 18, 22, 25] {
            let n = 1usize << exp;
            let sorted: Vec<u32> = (0..n as u64).map(|i| (i * 100 + 7) as u32).collect(); // distinct, < u32::MAX for n <= 2^25
            let mut rng = Rng(exp as u64);
            let qs: Vec<u32> = (0..4096).map(|_| rng.below(n as u64 * 100) as u32).collect();
            let (e, t) = (Eytzinger::build(&sorted), STree::build(&sorted));
            let r = [
                ns_per_query(&cfg, &qs, |x| std_search(&sorted, x), dependent),
                ns_per_query(&cfg, &qs, |x| branchless(&sorted, x), dependent),
                ns_per_query(&cfg, &qs, |x| branchless_unchecked(&sorted, x), dependent),
                ns_per_query(&cfg, &qs, |x| e.search(x, false), dependent),
                ns_per_query(&cfg, &qs, |x| e.search(x, true), dependent),
                ns_per_query(&cfg, &qs, |x| t.search(x, false), dependent),
                ns_per_query(&cfg, &qs, |x| t.search(x, true), dependent),
            ];
            println!("{:>7} ({:>4}) {:>9.1} {:>11.1} {:>11.1} {:>9.1} {:>13.1} {:>10.1} {:>11.1}", format!("2^{exp}"), human(n * 4), r[0], r[1], r[2], r[3], r[4], r[5], r[6]);
        }
    }

    println!("\n== Slotted pages of string keys: page size and ns per search over 20,000 pages (80 MB, random page per search) ==");
    let mut rng = Rng(3);
    let pages_n = 20_000;
    let key_sets: Vec<Vec<Vec<u8>>> = (0..pages_n)
        .map(|p| {
            let mut v: Vec<Vec<u8>> = (0..70).map(|_| format!("tenant-{:05}/orders/2026-{:02}/id-{:08}", p % 997, rng.below(12) + 1, rng.below(100_000_000)).into_bytes()).collect();
            v.sort();
            v.dedup();
            v
        })
        .collect();
    println!("{:<18} {:>12} {:>14}", "page kind", "bytes/page", "ns per search");
    for kind in [Kind::Plain, Kind::Prefix, Kind::PrefixHints] {
        let pages: Vec<Page> = key_sets.iter().map(|k| Page::build(k, kind)).collect();
        let targets: Vec<(usize, Vec<u8>)> = (0..4096).map(|_| { let p = rng.below(pages_n as u64) as usize; (p, key_sets[p][rng.below(key_sets[p].len() as u64) as usize].clone()) }).collect();
        let m = bench(&cfg, || { let mut s = 0usize; for (p, t) in &targets { s += pages[*p].search(t).unwrap_or_else(|e| e); } s });
        println!("{:<18} {:>12} {:>14.1}", format!("{kind:?}"), pages.iter().map(|p| p.bytes()).sum::<usize>() / pages.len(), summarize(&m.ns_per_iter).median / targets.len() as f64);
    }
}

fn human(b: usize) -> String {
    if b >= 1 << 20 { format!("{} MiB", b >> 20) } else if b >= 1 << 10 { format!("{} KiB", b >> 10) } else { format!("{b} B") }
}
