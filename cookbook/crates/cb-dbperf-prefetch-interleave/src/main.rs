//! `cargo run --release -p cb-dbperf-prefetch-interleave` (about 3 minutes).

use dbperf_prefetch::adaptive::distance;
use dbperf_prefetch::prefetch::{L2, NONE, OFFSET, REGISTER, SCALED, STREAM};
use dbperf_prefetch::table::*;
use dbperf_prefetch::tree::*;
use perf_measure::harness::{bench, Config};
use perf_measure::rng::Rng;
use perf_measure::stats::summarize;
use std::time::Duration;

/// Distances, group sizes and lane counts swept.
const BATCHES: [usize; 9] = [1, 2, 4, 8, 16, 32, 64, 128, 256];

fn per_item(cfg: &Config, items: usize, f: impl FnMut() -> usize) -> f64 {
    summarize(&bench(cfg, f).ns_per_iter).median / items as f64
}

fn main() {
    let cfg = Config { warmup: Duration::from_millis(150), samples: 10, target_sample: Duration::from_millis(60) };
    let mut rng = Rng(1);

    for (label, n) in [("small table, 64 K keys (1 MiB: fits L2)", 1usize << 16), ("large table, 8 M keys (256 MiB: memory)", 1 << 23)] {
        let keys: Vec<u64> = (0..n).map(|_| 1 + rng.below(1 << 50)).collect();
        let mut t = Table::with_capacity(n);
        for (i, &k) in keys.iter().enumerate() {
            t.insert(k, i as u32);
        }
        let q: Vec<u64> = (0..1 << 16).map(|i| if i % 2 == 0 { keys[rng.below(n as u64) as usize] } else { 1 + rng.below(1 << 50) }).collect();
        let mut out = vec![];
        println!("\n== Hash probe, {label}, table {} MiB: ns per lookup ==", t.bytes() >> 20);
        let plain = per_item(&cfg, q.len(), || { probe_plain(&t, &q, &mut out); out.len() });
        println!("{:<26} {:>8.1}", "plain", plain);
        let mut best = (f64::MAX, 0usize);
        for d in BATCHES {
            let v = per_item(&cfg, q.len(), || { probe_lookahead(&t, &q, d, &mut out); out.len() });
            if v < best.0 { best = (v, d); }
            println!("{:<26} {:>8.1}", format!("look-ahead d={d}"), v);
        }
        for g in BATCHES {
            let v = per_item(&cfg, q.len(), || { probe_group(&t, &q, g, &mut out); out.len() });
            println!("{:<26} {:>8.1}", format!("group g={g}"), v);
        }
        let mut chosen = 0;
        let v = per_item(&cfg, q.len(), || { chosen = probe_adaptive(&t, &q, &mut out); out.len() });
        println!("{:<26} {:>8.1}   (distance {chosen} from the first 100 probes, fixed for the other {})", "look-ahead measured", v, q.len() - 100);
        println!("-- prefetch forms, look-ahead d=16 (the forms differ on AArch64 only)");
        macro_rules! forms {
            ($($name:literal => $f:ident),*) => {$(
                let v = per_item(&cfg, q.len(), || { probe_lookahead_form::<$f>(&t, &q, 16, &mut out); out.len() });
                println!("{:<26} {:>8.1}", $name, v);
            )*};
        }
        forms!("no prefetch (same loop)" => NONE, "pldl1keep [address]" => REGISTER, "pldl1keep [base, offset]" => OFFSET,
            "pldl1keep [base, idx, lsl 3]" => SCALED, "pldl2keep [address]" => L2, "pldl1strm [address]" => STREAM);
        println!("adaptive rule: plain costs {:.1} ns per iteration -> distance {} (best in the sweep: d={})", plain, distance(plain, 4, 32), best.1);
    }

    let n = 1usize << 22;
    let keys: Vec<u64> = (0..n).map(|_| 1 + rng.below(1 << 40)).collect();
    println!("\n== Search tree, {} nodes ({} MiB), depth built ==", n, (n * 16) >> 20);
    let t = Tree::build(&keys);
    println!("deepest node: {} levels (a balanced tree would be 22)", t.depth());
    let q: Vec<u64> = (0..1 << 15).map(|i| if i % 2 == 0 { keys[rng.below(n as u64) as usize] } else { 1 + rng.below(1 << 40) }).collect();
    let mut out = vec![];
    println!("{:<22} {:>10}", "lanes in flight", "ns/lookup");
    let plain = per_item(&cfg, q.len(), || { lookup_plain(&t, &q, &mut out); out.len() });
    println!("{:<22} {:>10.1}", "1 (plain loop)", plain);
    for g in BATCHES {
        let v = per_item(&cfg, q.len(), || { lookup_amac(&t, &q, g, &mut out); out.len() });
        println!("{:<22} {:>10.1}   {:.1}x", format!("AMAC g={g}"), v, plain / v);
    }
}
