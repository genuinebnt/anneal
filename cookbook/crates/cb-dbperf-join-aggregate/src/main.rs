//! `cargo run --release -p cb-dbperf-join-aggregate` (about 4 minutes).

use dbperf_join::agg;
use dbperf_join::join::*;
use dbperf_join::radix;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::time::Duration;

fn per(cfg: &Config, n: usize, f: impl FnMut() -> (u64, u64)) -> f64 {
    summarize(&bench(cfg, f).ns_per_iter).median / n as f64
}

fn data(nb: usize, np: usize, absent_pct: u64, seed: u64) -> (Vec<u64>, Vec<u32>, Vec<u64>, Vec<u32>) {
    let mut rng = Rng(seed);
    let mut bk: Vec<u64> = Vec::with_capacity(nb);
    let mut seen = std::collections::HashSet::with_capacity(nb);
    while bk.len() < nb {
        let k = 1 + rng.below(1 << 40);
        if seen.insert(k) {
            bk.push(k);
        }
    }
    let bv: Vec<u32> = (0..nb as u32).collect();
    let pk: Vec<u64> = (0..np).map(|_| if rng.below(100) < absent_pct { (1 << 41) + rng.below(1 << 40) } else { bk[rng.below(nb as u64) as usize] }).collect();
    let pp: Vec<u32> = (0..np).map(|_| rng.below(1000) as u32).collect();
    (bk, bv, pk, pp)
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(100), samples: 8, target_sample: Duration::from_millis(60) };

    println!("== 1. Probe only (table already built), 2^22 probes, half absent: ns per probe ==");
    println!("{:>12} {:>10} {:>10} {:>10} {:>10}", "build rows", "table MiB", "chained", "flat", "tagged");
    for exp in [14u32, 18, 21, 23] {
        let nb = 1usize << exp;
        let (bk, bv, pk, pp) = data(nb, 1 << 22, 50, exp as u64);
        let (c, f, t) = (Chained::build(&bk, &bv), Flat::build(&bk, &bv), Tagged::build(&bk, &bv));
        println!(
            "{:>12} {:>10} {:>10.1} {:>10.1} {:>10.1}",
            format!("2^{exp}"),
            f.bytes() >> 20,
            per(&cfg, pk.len(), || probe(&c, &pk, &pp)),
            per(&cfg, pk.len(), || probe(&f, &pk, &pp)),
            per(&cfg, pk.len(), || probe(&t, &pk, &pp)),
        );
    }

    println!("\n== 2. Does the tag matter? 2^23 build rows, ns per probe, by share of absent keys ==");
    println!("{:>10} {:>10} {:>10} {:>10}", "absent", "chained", "flat", "tagged");
    let nb = 1usize << 23;
    let (bk, bv, _, _) = data(nb, 0, 0, 77);
    let (c, f, t) = (Chained::build(&bk, &bv), Flat::build(&bk, &bv), Tagged::build(&bk, &bv));
    let mut rng = Rng(5);
    for absent in [0u64, 50, 90, 99] {
        let pk: Vec<u64> = (0..1 << 22).map(|_| if rng.below(100) < absent { (1 << 41) + rng.below(1 << 40) } else { bk[rng.below(nb as u64) as usize] }).collect();
        let pp: Vec<u32> = vec![1; pk.len()];
        println!("{:>9}% {:>10.1} {:>10.1} {:>10.1}", absent, per(&cfg, pk.len(), || probe(&c, &pk, &pp)), per(&cfg, pk.len(), || probe(&f, &pk, &pp)), per(&cfg, pk.len(), || probe(&t, &pk, &pp)));
    }

    println!("\n== 3. Whole join (build + probe, partitioning included): ns per probe row, 2^22 probes, half absent ==");
    println!("{:>12} {:>12} {:>12} {:>14} {:>14}", "build rows", "one table", "radix 8 bits", "radix 8, WC", "radix 10, WC");
    for exp in [18u32, 21, 23] {
        let (bk, bv, pk, pp) = data(1 << exp, 1 << 22, 50, exp as u64 + 100);
        println!(
            "{:>12} {:>12.1} {:>12.1} {:>14.1} {:>14.1}",
            format!("2^{exp}"),
            per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, 0, false)),
            per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, 8, false)),
            per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, 8, true)),
            per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, 10, true)),
        );
    }

    println!("\n== 3b. Partition bits: ns per probe row for the whole join, and ns per row for the scatter of the 2^22 probes alone ==");
    println!("{:>12} {:>6} {:>12} {:>12} {:>14} {:>14}", "build rows", "bits", "join plain", "join WC", "scatter plain", "scatter WC");
    for exp in [21u32, 23] {
        let (bk, bv, pk, pp) = data(1 << exp, 1 << 22, 50, exp as u64 + 100);
        for bits in [4u32, 6, 8, 10, 12, 14] {
            println!(
                "{:>12} {:>6} {:>12.1} {:>12.1} {:>14.2} {:>14.2}",
                format!("2^{exp}"),
                bits,
                per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, bits, false)),
                per(&cfg, pk.len(), || radix::join(&bk, &bv, &pk, &pp, bits, true)),
                per(&cfg, pk.len(), || (radix::partition_plain(&pk, &pp, bits).len() as u64, 0)),
                per(&cfg, pk.len(), || (radix::partition_wc(&pk, &pp, bits).len() as u64, 0)),
            );
        }
    }

    println!("\n== 4. Group-by SUM, 8 M rows: ns per row ==");
    println!("{:<34} {:>9} {:>9} {:>14}", "keys", "std map", "flat", "flat + preagg");
    let n = 8 << 20;
    let mut rng = Rng(9);
    for (label, card, hot) in [("16 groups", 16u64, false), ("4,096 groups", 4096, false), ("262,144 groups", 262_144, false), ("8 M groups, uniform", 8 << 20, false), ("8 M groups, 90% on 64 hot", 8 << 20, true)] {
        let keys: Vec<u64> = (0..n).map(|_| 1 + if hot && rng.below(10) < 9 { rng.below(64) } else { rng.below(card) }).collect();
        let vals: Vec<u32> = (0..n).map(|_| rng.below(100) as u32).collect();
        let t = |f: &dyn Fn() -> Vec<(u64, u64)>| summarize(&bench(&cfg, || f().len()).ns_per_iter).median / n as f64;
        println!("{:<34} {:>9.1} {:>9.1} {:>14.1}", label, t(&|| agg::std_map(&keys, &vals)), t(&|| agg::flat(&keys, &vals)), t(&|| agg::preagg(&keys, &vals, 4096)));
    }
}
