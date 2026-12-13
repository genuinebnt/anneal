//! `cargo run --release -p cb-dbperf-lsm-tuning` (a few minutes).

use dbperf_lsm::lsm::*;
use dbperf_lsm::memtable::*;
use perf_measure::histogram::Histogram;
use perf_measure::rng::Rng;
use std::time::Instant;

fn load(cfg: Config, puts: usize, distinct: u64, vlen: usize, seed: u64) -> Lsm {
    let mut l = Lsm::new(cfg);
    let mut r = Rng(seed);
    let v = vec![9u8; vlen];
    for _ in 0..puts {
        l.put(r.below(distinct) * 2, v.clone()); // even keys present, odd keys absent
    }
    l.settle();
    l
}

fn lookups(l: &mut Lsm, distinct: u64, n: usize, present: bool) -> (f64, f64, f64, f64) {
    let mut r = Rng(99);
    let before = l.stats.clone();
    let t = Instant::now();
    let mut found = 0u64;
    for _ in 0..n {
        let k = r.below(distinct) * 2 + if present { 0 } else { 1 };
        if l.get(k).is_some() {
            found += 1;
        }
    }
    let ns = t.elapsed().as_nanos() as f64 / n as f64;
    std::hint::black_box(found);
    let s = &l.stats;
    (ns, (s.blocks_read - before.blocks_read) as f64 / n as f64, (s.bytes_read - before.bytes_read) as f64 / n as f64, (s.bloom_false_pos - before.bloom_false_pos) as f64 / n as f64)
}

fn base() -> Config {
    Config { mem_bytes: 4 << 20, block_size: 4096, bits_per_key: 10, policy: Policy::Tiered(4), separate_at: None, slice: None }
}

fn main() {
    let distinct = 1_000_000u64;

    println!("== 1. Bloom bits per key: 1 M keys of 64 B, tiered (4), 200 k lookups each ==");
    println!("{:>5} {:>10} {:>16} {:>12} {:>14} {:>12}", "bits", "filter MiB", "absent: ns, blocks", "absent fp/lookup", "present: ns, blocks", "runs");
    for bpk in [0u32, 2, 5, 10, 16] {
        let mut l = load(Config { bits_per_key: bpk, ..base() }, 1_500_000, distinct, 56, 1);
        let (f, _) = l.filter_and_index_bytes();
        let a = lookups(&mut l, distinct, 200_000, false);
        let p = lookups(&mut l, distinct, 200_000, true);
        println!("{:>5} {:>10.2} {:>10.0} {:>5.2} {:>12.3} {:>9.0} {:>5.2} {:>12}", bpk, f as f64 / 1048576.0, a.0, a.1, a.3, p.0, p.1, l.runs().iter().sum::<usize>());
    }

    println!("\n== 2. Block size: 1 M keys of 64 B, leveled (10), 10 bits, present-key lookups ==");
    println!("{:>8} {:>11} {:>14} {:>10}", "block", "index KiB", "bytes read/get", "ns/get");
    for bs in [512usize, 1024, 4096, 16384, 65536] {
        let mut l = load(Config { block_size: bs, policy: Policy::Leveled(10), ..base() }, 1_500_000, distinct, 56, 2);
        let (_, ix) = l.filter_and_index_bytes();
        let p = lookups(&mut l, distinct, 200_000, true);
        println!("{:>8} {:>11.0} {:>14.0} {:>10.0}", bs, ix as f64 / 1024.0, p.2, p.0);
    }

    println!("\n== 3. Compaction policy: 2 M puts over 1 M keys of 64 B ==");
    println!("{:>12} {:>10} {:>10} {:>6} {:>14} {:>14}", "policy", "write amp", "space amp", "runs", "present: ns, blk", "absent: ns, blk");
    for p in [Policy::Leveled(4), Policy::Leveled(10), Policy::Tiered(4), Policy::Tiered(10)] {
        let mut l = load(Config { policy: p, ..base() }, 2_000_000, distinct, 56, 3);
        let live = {
            // distinct keys actually written, 64 bytes each
            let mut r = Rng(3);
            let mut seen = vec![false; distinct as usize];
            for _ in 0..2_000_000 {
                seen[r.below(distinct) as usize] = true;
            }
            seen.iter().filter(|&&x| x).count() as f64 * 64.0
        };
        let a = lookups(&mut l, distinct, 100_000, true);
        let z = lookups(&mut l, distinct, 100_000, false);
        println!(
            "{:>12} {:>10.2} {:>10.2} {:>6} {:>8.0} {:>5.2} {:>9.0} {:>5.2}",
            format!("{p:?}"),
            l.stats.table_bytes_written as f64 / l.stats.user_bytes as f64,
            l.table_bytes() as f64 / live,
            l.runs().iter().sum::<usize>(),
            a.0, a.1, z.0, z.1
        );
    }

    println!("\n== 4. Write stalls: 1.5 M puts, 1 MiB memtable, leveled (4); put latency in microseconds ==");
    println!("{:>14} {:>8} {:>8} {:>9} {:>9} {:>9} {:>7}", "compaction", "p50", "p99", "p99.9", "p99.99", "max", "stalls");
    for (name, slice) in [("inline", None), ("slice 16", Some(16usize)), ("slice 64", Some(64)), ("slice 256", Some(256)), ("slice 1024", Some(1024))] {
        let mut l = Lsm::new(Config { mem_bytes: 1 << 20, policy: Policy::Leveled(4), slice, ..base() });
        let mut r = Rng(4);
        let v = vec![1u8; 56];
        let mut h = Histogram::new();
        for _ in 0..1_500_000 {
            let k = r.below(2_000_000);
            let t = Instant::now();
            l.put(k, v.clone());
            h.record(t.elapsed().as_nanos() as u64);
        }
        println!(
            "{:>14} {:>8.2} {:>8.2} {:>9.1} {:>9.0} {:>9.0} {:>7}",
            name,
            h.quantile(0.5) as f64 / 1000.0,
            h.quantile(0.99) as f64 / 1000.0,
            h.quantile(0.999) as f64 / 1000.0,
            h.quantile(0.9999) as f64 / 1000.0,
            h.max() as f64 / 1000.0,
            l.stats.stalls
        );
    }

    println!("\n== 5. Memtable: 500 k puts over 100 k keys (value 56 B), ns per op ==");
    println!("{:>10} {:>10} {:>10} {:>14}", "memtable", "put", "get", "sorted drain");
    fn bench<M: Memtable + Default>(name: &str) {
        let mut m = M::default();
        let mut r = Rng(6);
        let v = vec![3u8; 56];
        let t = Instant::now();
        for _ in 0..500_000 {
            m.put(r.below(100_000), v.clone());
        }
        let put = t.elapsed().as_nanos() as f64 / 500_000.0;
        let t = Instant::now();
        let mut f = 0;
        for _ in 0..500_000 {
            f += m.get(r.below(100_000)).is_some() as u64;
        }
        std::hint::black_box(f);
        let get = t.elapsed().as_nanos() as f64 / 500_000.0;
        let n = m.len();
        let t = Instant::now();
        let d = m.drain_sorted();
        let dr = t.elapsed().as_nanos() as f64 / n as f64;
        std::hint::black_box(d.len());
        println!("{:>10} {:>10.0} {:>10.0} {:>14.0}", name, put, get, dr);
    }
    bench::<Ordered>("ordered");
    bench::<HashLog>("hash+log");

    println!("\n== 6. Value separation: 600 k puts over 100 k keys, 1 MiB memtable (physical bytes), leveled (10), 10 bits ==");
    println!("{:>8} {:>10} {:>12} {:>12} {:>10} {:>10}", "value", "separate", "tree write amp", "total w amp", "get ns", "tree MiB");
    for vlen in [128usize, 1024, 4096] {
        for sep in [None, Some(64usize)] {
            let mut l = load(Config { mem_bytes: 1 << 20, policy: Policy::Leveled(10), separate_at: sep, ..base() }, 600_000, 100_000, vlen, 7);
            let p = lookups(&mut l, 100_000, 100_000, true);
            let u = l.stats.user_bytes as f64;
            println!(
                "{:>8} {:>10} {:>12.2} {:>12.2} {:>10.0} {:>10.1}",
                vlen,
                if sep.is_some() { ">= 64 B" } else { "no" },
                l.stats.table_bytes_written as f64 / u,
                (l.stats.table_bytes_written + l.stats.vlog_bytes) as f64 / u,
                p.0,
                l.table_bytes() as f64 / 1048576.0
            );
        }
    }
}
