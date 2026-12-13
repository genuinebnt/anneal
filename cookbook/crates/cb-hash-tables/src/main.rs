//! Every table of the lab. `cargo run --release -p cb-hash-tables` (about 1 minute).

use hash_tables::hashers::*;
use hash_tables::linear::Linear;
use hash_tables::ns_per;
use hash_tables::swiss::{Group, Swar, Swiss};
use perf_measure::rng::Rng;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::hint::black_box;
use std::time::Instant;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    heading("1. Speed: ns to hash one input");
    println!("{:>12} {:>8} {:>8} {:>8} {:>8}", "input", "Fx", "Fold", "FNV-1a", "SipHash13");
    for len in [8usize, 16, 64, 1024] {
        let data: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
        let t = |h: fn(&[u8]) -> u64| ns_per(100.0, || { let mut s = 0u64; for i in 0..100 { s = s.wrapping_add(h(black_box(&data[..len - (i & 1)]))); } s });
        println!("{:>9} B {:>8.1} {:>8.1} {:>8.1} {:>8.1}", len, t(fx), t(fold_hash), t(fnv), t(sip));
    }

    heading("2. Quality: avalanche (ideal mean 0.5, worst pair 0), and the fullest of 1,024 buckets for 100,000 keys");
    println!("{:<8} {:>10} {:>12} {:>14} {:>16} {:>16}", "hash", "mean flip", "worst pair", "stride 1", "stride 4,096", "stride 1,048,576");
    type Row = (&'static str, fn(u64) -> u64);
    let rows: [Row; 4] = [
        ("Fx", |k| fx(&k.to_le_bytes())),
        ("Fold", |k| fold_hash(&k.to_le_bytes())),
        ("FNV-1a", |k| fnv(&k.to_le_bytes())),
        ("SipHash", |k| sip(&k.to_le_bytes())),
    ];
    for (name, h) in rows {
        let (m, w) = avalanche(h, 2000);
        println!("{name:<8} {m:>10.3} {w:>12.3} {:>14} {:>16} {:>16}", fullest_bucket(h, 100_000, 1, 10), fullest_bucket(h, 100_000, 1 << 12, 10), fullest_bucket(h, 100_000, 1 << 20, 10));
    }
    println!("(an even spread puts about 98 keys in each bucket, and the fullest is near 125)");

    heading("3. HashDoS: insert n keys of the form i * 2^32 into a std HashMap (total ms)");
    println!("{:>8} {:>12} {:>12} {:>12}", "n", "Fx", "Fold", "SipHash");
    for n in [2_000u64, 4_000, 8_000, 16_000] {
        fn time<S: BuildHasher + Default>(n: u64) -> f64 {
            let t0 = Instant::now();
            let mut m: HashMap<u64, u64, S> = HashMap::default();
            for i in 0..n {
                m.insert(i << 32, i);
            }
            assert_eq!(m.len() as u64, n);
            black_box(&m);
            t0.elapsed().as_secs_f64() * 1e3
        }
        println!("{n:>8} {:>12.2} {:>12.2} {:>12.2}", time::<FxBuild>(n), time::<FoldBuild>(n), time::<std::hash::RandomState>(n));
    }

    heading("4. Lookups at fixed load (ns per lookup, and slots or groups visited per lookup). Keys are 0..n, misses are far outside");
    println!("{:>10} {:>6} {:<16} {:>10} {:>10} {:>12} {:>12}", "buckets", "load", "table", "hit ns", "miss ns", "hit probes", "miss probes");
    for bits in [12u32, 20] {
        let buckets = 1usize << bits;
        for load in [0.5f64, 0.75, 0.86] {
            let n = (buckets as f64 * load) as u64;
            let mut rng = Rng(7);
            let hits: Vec<u64> = (0..100_000).map(|_| rng.below(n)).collect();
            let misses: Vec<u64> = (0..100_000).map(|_| 1_000_000_000 + rng.below(1 << 40)).collect();
            let mut lin = Linear::with_buckets(buckets, mix64);
            let mut sw = Swiss::<Swar>::with_buckets(buckets, mix64);
            for k in 0..n {
                lin.insert(k, k);
                sw.insert(k, k);
            }
            fn row<G: Group>(name: &str, t: &Swiss<G>, hits: &[u64], misses: &[u64], buckets: usize, load: f64) {
                let h = ns_per(hits.len() as f64, || hits.iter().map(|&k| t.get(k).unwrap_or(0)).fold(0u64, u64::wrapping_add));
                let m = ns_per(misses.len() as f64, || misses.iter().map(|&k| t.get(k).unwrap_or(0)).fold(0u64, u64::wrapping_add));
                let hp = hits.iter().take(20_000).map(|&k| t.probe_groups(k)).sum::<usize>() as f64 / 20_000.0;
                let mp = misses.iter().take(20_000).map(|&k| t.probe_groups(k)).sum::<usize>() as f64 / 20_000.0;
                println!("{buckets:>10} {load:>6.2} {name:<16} {h:>10.1} {m:>10.1} {hp:>12.2} {mp:>12.2}");
            }
            let h = ns_per(hits.len() as f64, || hits.iter().map(|&k| lin.get(k).unwrap_or(0)).fold(0u64, u64::wrapping_add));
            let m = ns_per(misses.len() as f64, || misses.iter().map(|&k| lin.get(k).unwrap_or(0)).fold(0u64, u64::wrapping_add));
            let hp = hits.iter().take(20_000).map(|&k| lin.probes(k)).sum::<usize>() as f64 / 20_000.0;
            let mp = misses.iter().take(20_000).map(|&k| lin.probes(k)).sum::<usize>() as f64 / 20_000.0;
            println!("{buckets:>10} {load:>6.2} {:<16} {h:>10.1} {m:>10.1} {hp:>12.2} {mp:>12.2}", "linear probing");
            row("swiss, SWAR x8", &sw, &hits, &misses, buckets, load);
            #[cfg(target_arch = "x86_64")]
            {
                let mut s2 = Swiss::<hash_tables::swiss::sse2::Sse2>::with_buckets(buckets, mix64);
                for k in 0..n {
                    s2.insert(k, k);
                }
                row("swiss, SSE2 x16", &s2, &hits, &misses, buckets, load);
            }
        }
    }

    heading("5. Growing from empty: 1,000,000 inserts (ns per insert) and then 1,000,000 lookups (ns per lookup)");
    let keys: Vec<u64> = { let mut r = Rng(3); (0..1_000_000).map(|_| r.next_u64() >> 1).collect() };
    fn std_row<S: BuildHasher + Default>(keys: &[u64]) -> (f64, f64) {
        let t0 = Instant::now();
        let mut m: HashMap<u64, u64, S> = HashMap::default();
        for &k in keys {
            m.insert(k, k);
        }
        let ins = t0.elapsed().as_nanos() as f64 / keys.len() as f64;
        let look = ns_per(keys.len() as f64, || keys.iter().map(|k| m.get(k).copied().unwrap_or(0)).fold(0u64, u64::wrapping_add));
        (ins, look)
    }
    fn swiss_row<G: Group>(keys: &[u64]) -> (f64, f64) {
        let t0 = Instant::now();
        let mut m = Swiss::<G>::new(mix64);
        for &k in keys {
            m.insert(k, k);
        }
        let ins = t0.elapsed().as_nanos() as f64 / keys.len() as f64;
        let look = ns_per(keys.len() as f64, || keys.iter().map(|&k| m.get(k).unwrap_or(0)).fold(0u64, u64::wrapping_add));
        (ins, look)
    }
    // Three rounds, tables interleaved, so a slow patch of the machine hits each of them; the table shows the best and worst round.
    type Runner = (&'static str, Box<dyn Fn(&[u64]) -> (f64, f64)>);
    let mut runners: Vec<Runner> = vec![
        ("std, SipHash", Box::new(std_row::<std::hash::RandomState>)),
        ("std, Fx", Box::new(std_row::<FxBuild>)),
        ("std, Fold", Box::new(std_row::<FoldBuild>)),
        ("ours, SWAR x8", Box::new(swiss_row::<Swar>)),
    ];
    #[cfg(target_arch = "x86_64")]
    runners.push(("ours, SSE2 x16", Box::new(swiss_row::<hash_tables::swiss::sse2::Sse2>)));
    let mut results: Vec<Vec<(f64, f64)>> = vec![Vec::new(); runners.len()];
    for _ in 0..3 {
        for (i, (_, f)) in runners.iter().enumerate() {
            results[i].push(f(&keys));
        }
    }
    println!("{:<22} {:>20} {:>20}", "table", "insert (best-worst)", "lookup (best-worst)");
    for ((name, _), r) in runners.iter().zip(&results) {
        let range = |f: fn(&(f64, f64)) -> f64| {
            let (lo, hi) = r.iter().map(f).fold((f64::MAX, 0.0f64), |(l, h), x| (l.min(x), h.max(x)));
            format!("{lo:.0} - {hi:.0}")
        };
        println!("{name:<22} {:>20} {:>20}", range(|x| x.0), range(|x| x.1));
    }

    heading("6. Tombstones: a table of 131,072 slots, then 2,000,000 random replacements (remove one key, insert another)");
    for live_n in [20_000usize, 100_000] {
        let mut t = Swiss::<Swar>::with_buckets(131_072, mix64);
        let mut rng = Rng(11);
        let mut live: Vec<u64> = Vec::new();
        for _ in 0..live_n {
            let k = rng.next_u64() >> 1;
            t.insert(k, k);
            live.push(k);
        }
        let mut max_tomb = 0;
        for step in 0..2_000_000 {
            let i = rng.below(live.len() as u64) as usize;
            t.remove(live[i]);
            let k = rng.next_u64() >> 1;
            t.insert(k, k);
            live[i] = k;
            if step % 1000 == 0 {
                max_tomb = max_tomb.max(t.stats().tombstones);
            }
        }
        let s = t.stats();
        println!("{live_n:>7} live keys ({:.0}% of the start size): ends with {} slots, {} tombstones, most seen {max_tomb}", 100.0 * live_n as f64 / 131_072.0, s.buckets, s.tombstones);
        assert!(live.iter().all(|&k| t.get(k) == Some(k)));
    }
}
