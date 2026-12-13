//! `cargo run --release -p cb-dbperf-lsm-tuning` (a few minutes). `-- disk` runs the sweeps with tables in files under the
//! temp directory instead: on macOS the reads and writes skip the cache (`F_NOCACHE`) and reach the drive.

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

/// A tree with its tables in a fresh temporary directory, loaded like `load`. Returns the load time in seconds too.
fn load_disk(dir: &std::path::Path, cfg: Config, puts: usize, distinct: u64, vlen: usize, seed: u64) -> (Lsm, f64) {
    let mut l = Lsm::on_disk(cfg, dir);
    let mut r = Rng(seed);
    let v = vec![9u8; vlen];
    let t = Instant::now();
    for _ in 0..puts {
        l.put(r.below(distinct) * 2, v.clone());
    }
    l.settle();
    (l, t.elapsed().as_secs_f64())
}

/// Latency of `n` gets, half of present keys, as a histogram.
fn get_latency(l: &mut Lsm, distinct: u64, n: usize, present: bool) -> (Histogram, f64) {
    let mut r = Rng(99);
    let mut h = Histogram::new();
    let before = l.stats.blocks_read;
    for _ in 0..n {
        let k = r.below(distinct) * 2 + if present { 0 } else { 1 };
        let t = Instant::now();
        std::hint::black_box(l.get(k));
        h.record(t.elapsed().as_nanos() as u64);
    }
    (h, (l.stats.blocks_read - before) as f64 / n as f64)
}

fn us(n: u64) -> f64 {
    n as f64 / 1000.0
}

fn disk_tables() {
    let dir = std::env::temp_dir().join(format!("dbperf-lsm-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let distinct = 1_000_000u64;
    let lookups_n = 10_000;

    println!("== D1. Bloom bits per key, tables in files: 1 M keys of 64 B, tiered (4), {lookups_n} gets each; microseconds ==");
    println!("{:>5} {:>16} {:>10} {:>10} {:>16} {:>10} {:>10}", "bits", "absent: blocks", "p50", "p99", "present: blocks", "p50", "p99");
    for bpk in [0u32, 2, 5, 10, 16] {
        let (mut l, _) = load_disk(&dir, Config { bits_per_key: bpk, ..base() }, 1_500_000, distinct, 56, 1);
        let (a, ab) = get_latency(&mut l, distinct, lookups_n, false);
        let (p, pb) = get_latency(&mut l, distinct, lookups_n, true);
        println!("{:>5} {:>16.2} {:>10.1} {:>10.1} {:>16.2} {:>10.1} {:>10.1}", bpk, ab, us(a.quantile(0.5)), us(a.quantile(0.99)), pb, us(p.quantile(0.5)), us(p.quantile(0.99)));
    }

    println!("\n== D2. Block size, tables in files: 1 M keys of 64 B, leveled (10), 10 bits, {lookups_n} present-key gets; microseconds ==");
    println!("{:>8} {:>11} {:>14} {:>10} {:>10} {:>12}", "block", "index KiB", "bytes read/get", "p50", "p99", "load, s");
    for bs in [512usize, 1024, 4096, 16384, 65536, 262144] {
        let (mut l, secs) = load_disk(&dir, Config { block_size: bs, policy: Policy::Leveled(10), ..base() }, 1_500_000, distinct, 56, 2);
        let (_, ix) = l.filter_and_index_bytes();
        let before = l.stats.bytes_read;
        let (p, _) = get_latency(&mut l, distinct, lookups_n, true);
        let bytes = (l.stats.bytes_read - before) as f64 / lookups_n as f64;
        println!("{:>8} {:>11.0} {:>14.0} {:>10.1} {:>10.1} {:>12.2}", bs, ix as f64 / 1024.0, bytes, us(p.quantile(0.5)), us(p.quantile(0.99)), secs);
    }

    println!("\n== D3. Compaction policy, tables in files: 2 M puts over 1 M keys of 64 B; gets in microseconds ==");
    println!("{:>12} {:>8} {:>10} {:>6} {:>12} {:>10} {:>12} {:>10}", "policy", "load, s", "write amp", "runs", "present p50", "p99", "absent p50", "p99");
    for policy in [Policy::Leveled(4), Policy::Leveled(10), Policy::Tiered(4), Policy::Tiered(10)] {
        let (mut l, secs) = load_disk(&dir, Config { policy, ..base() }, 2_000_000, distinct, 56, 3);
        let (p, _) = get_latency(&mut l, distinct, lookups_n, true);
        let (a, _) = get_latency(&mut l, distinct, lookups_n, false);
        println!(
            "{:>12} {:>8.2} {:>10.2} {:>6} {:>12.1} {:>10.1} {:>12.1} {:>10.1}",
            format!("{policy:?}"),
            secs,
            l.stats.table_bytes_written as f64 / l.stats.user_bytes as f64,
            l.runs().iter().sum::<usize>(),
            us(p.quantile(0.5)),
            us(p.quantile(0.99)),
            us(a.quantile(0.5)),
            us(a.quantile(0.99))
        );
    }

    println!("\n== D4. Tails with compaction running: 600 k puts, 1 MiB memtable, leveled (4); a get of a present key every 50 puts; microseconds ==");
    println!("{:>12} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}", "compaction", "op", "p50", "p99", "p99.9", "max", "stalls");
    for (name, slice) in [("inline", None), ("slice 64", Some(64usize)), ("slice 1024", Some(1024))] {
        let mut l = Lsm::on_disk(Config { mem_bytes: 1 << 20, policy: Policy::Leveled(4), slice, ..base() }, &dir);
        let mut r = Rng(4);
        let v = vec![1u8; 56];
        let (mut puts, mut gets) = (Histogram::new(), Histogram::new());
        let mut keys = Vec::new();
        for i in 0..600_000u32 {
            let k = r.below(2_000_000);
            let t = Instant::now();
            l.put(k, v.clone());
            puts.record(t.elapsed().as_nanos() as u64);
            keys.push(k);
            if i % 50 == 49 {
                let q = keys[r.below(keys.len() as u64) as usize];
                let t = Instant::now();
                std::hint::black_box(l.get(q));
                gets.record(t.elapsed().as_nanos() as u64);
            }
        }
        // the same gets with no writes and no compaction
        l.settle();
        let mut quiet = Histogram::new();
        for _ in 0..12_000 {
            let q = keys[r.below(keys.len() as u64) as usize];
            let t = Instant::now();
            std::hint::black_box(l.get(q));
            quiet.record(t.elapsed().as_nanos() as u64);
        }
        for (op, h) in [("put", &puts), ("get", &gets), ("quiet get", &quiet)] {
            println!("{:>12} {:>9} {:>9.1} {:>9.1} {:>9.1} {:>9.0} {:>9}", name, op, us(h.quantile(0.5)), us(h.quantile(0.99)), us(h.quantile(0.999)), us(h.max()), l.stats.stalls);
        }
    }
    std::fs::remove_dir(&dir).unwrap();
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("disk") {
        return disk_tables();
    }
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
