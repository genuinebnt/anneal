//! `cargo run --release -p cb-dbperf-sort-kernels` (about 2 minutes).

use dbperf_sort::keys::*;
use dbperf_sort::merge::*;
use dbperf_sort::radix::lsd_u64;
use dbperf_sort::topk;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::time::Duration;

fn ns(cfg: &Config, n: usize, f: impl FnMut() -> u64) -> f64 {
    summarize(&bench(cfg, f).ns_per_iter).median / n as f64
}

fn rows(n: usize, distinct_a: u64, seed: u64) -> Vec<Row> {
    let mut r = Rng(seed);
    (0..n)
        .map(|_| Row {
            a: r.below(distinct_a) as i64 - (distinct_a / 2) as i64,
            b: if r.below(10) == 0 { None } else { Some(r.below(1_000_000) as f64 / 7.0 - 5000.0) },
            s: format!("k{}", r.below(1000)),
        })
        .collect()
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 8, target_sample: Duration::from_millis(80) };

    println!("== 1. ORDER BY a, b DESC NULLS FIRST, s: ns per row (clone of row indices included) ==");
    println!("{:>9} {:>12} {:>12} {:>12} {:>12}", "rows", "distinct a", "comparator", "bytes/row", "packed u128");
    for (n, d) in [(1usize << 16, 1u64 << 20), (1 << 20, 1 << 20), (1 << 20, 1 << 6)] {
        let r = rows(n, d, 3);
        println!(
            "{:>9} {:>12} {:>12.1} {:>12.1} {:>12.1}",
            n,
            d,
            ns(&cfg, n, || sort_comparator(&r)[0] as u64),
            ns(&cfg, n, || sort_bytes(&r)[0] as u64),
            ns(&cfg, n, || sort_packed(&r)[0] as u64),
        );
    }

    println!("\n== 2. u64 sort, 4M keys: ns per key by key range (passes run in brackets) ==");
    println!("{:>12} {:>10} {:>16}", "range", "std", "radix [passes]");
    let n = 1usize << 22;
    for bits in [8u32, 16, 32, 64] {
        let mut r = Rng(9);
        let src: Vec<u64> = (0..n).map(|_| if bits == 64 { r.next_u64() } else { r.below(1u64 << bits) }).collect();
        let t_std = ns(&cfg, n, || {
            let mut v = src.clone();
            v.sort_unstable();
            v[n / 2]
        });
        let mut passes = 0;
        let t_rad = ns(&cfg, n, || {
            let mut v = src.clone();
            passes = lsd_u64(&mut v);
            v[n / 2]
        });
        println!("{:>12} {:>10.1} {:>10.1} [{}]", format!("2^{bits}"), t_std, t_rad, passes);
    }

    println!("\n== 3. k-way merge of 4M keys: ns per output key ==");
    println!("{:>8} {:>10} {:>12}", "runs", "heap", "loser tree");
    for k in [2usize, 8, 64, 512] {
        let mut r = Rng(21);
        let runs: Vec<Vec<u64>> = (0..k)
            .map(|_| {
                let mut v: Vec<u64> = (0..n / k).map(|_| r.next_u64() >> 1).collect();
                v.sort_unstable();
                v
            })
            .collect();
        println!("{:>8} {:>10.1} {:>12.1}", k, ns(&cfg, n, || merge_heap(&runs)[n / 2]), ns(&cfg, n, || merge_loser(&runs)[n / 2]));
    }

    println!("\n== 3b. The same runs merged two at a time (log2 k passes), and two runs of 2M keys alone: ns per output key ==");
    print!("{:>8}", "runs");
    for (name, _) in merge2_kernels() {
        print!(" {:>14}", name);
    }
    println!();
    for k in [2usize, 8, 64, 512] {
        let mut r = Rng(21);
        let runs: Vec<Vec<u64>> = (0..k)
            .map(|_| {
                let mut v: Vec<u64> = (0..n / k).map(|_| r.next_u64() >> 1).collect();
                v.sort_unstable();
                v
            })
            .collect();
        print!("{:>8}", k);
        for (_, kernel) in merge2_kernels() {
            if k == 2 {
                // one pass, into a buffer that is already allocated and touched
                let mut out = Vec::with_capacity(n);
                print!(" {:>14.2}", ns(&cfg, n, || {
                    out.clear();
                    kernel(&runs[0], &runs[1], &mut out);
                    out[n / 2]
                }));
            } else {
                print!(" {:>14.2}", ns(&cfg, n, || merge_cascade(&runs, kernel)[n / 2]));
            }
        }
        println!();
    }

    println!("\n== 4. smallest k of 4M random keys: ns per input key ==");
    println!("{:>8} {:>8} {:>10} {:>10} {:>14}", "k", "heap", "partial", "full sort", "sample+partial");
    let mut r = Rng(5);
    let data: Vec<u64> = (0..n).map(|_| r.next_u64()).collect();
    for k in [10usize, 1000, 100_000, 2_000_000] {
        println!(
            "{:>8} {:>8.2} {:>10.2} {:>10.2} {:>14.2}",
            k,
            ns(&cfg, n, || topk::heap(&data, k)[0]),
            ns(&cfg, n, || topk::partial(&data, k)[0]),
            ns(&cfg, n, || topk::full(&data, k)[0]),
            ns(&cfg, n, || topk::sample_filter(&data, k)[0]),
        );
    }
}
