//! `cargo run --release -p cb-dbperf-latches-timestamps` (about 2 minutes). The VM has 4 vCPUs: rows with 8 threads share cores.

use dbperf_conc::index::*;
use dbperf_conc::locktable::LockTable;
use dbperf_conc::timestamps::*;
use dbperf_conc::versions::*;
use perf_measure::rng::Rng;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

const SECS: f64 = 0.4;

/// Run `body(thread, stop)` on `threads` threads for SECS and return total ops per second in millions.
fn run<F>(threads: usize, body: F) -> f64
where
    F: Fn(usize, &AtomicBool) -> u64 + Sync,
{
    let stop = AtomicBool::new(false);
    let t0 = Instant::now();
    let total: u64 = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let (body, stop) = (&body, &stop);
                s.spawn(move || body(t, stop))
            })
            .collect();
        std::thread::sleep(Duration::from_secs_f64(SECS));
        stop.store(true, Relaxed);
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    total as f64 / t0.elapsed().as_secs_f64() / 1e6
}

fn preload(ix: &dyn Index) -> Vec<u64> {
    let mut keys = vec![];
    for l in 0..LEAVES as u64 {
        for j in 0..16u64 {
            let k = l * SPAN + j * 4;
            assert!(ix.upsert(k, k << 32));
            keys.push(k);
        }
    }
    keys
}

fn mixed(ix: &dyn Index, keys: &[u64], hot: bool, write_pct: u64, threads: usize) -> f64 {
    run(threads, |t, stop| {
        let mut r = Rng(t as u64 * 31 + 7);
        let mut n = 0u64;
        let hot_keys = keys.len() / 100;
        while !stop.load(Relaxed) {
            for _ in 0..64 {
                let i = if hot && r.below(100) < 80 { r.below(hot_keys as u64) } else { r.below(keys.len() as u64) } as usize;
                let k = keys[i];
                if r.below(100) < write_pct {
                    ix.update(k, (k << 32) | (n & 0xFFFF));
                } else {
                    std::hint::black_box(ix.get(k));
                }
                n += 1;
            }
        }
        n
    })
}

fn stamps<A: Allocator>(a: &A, threads: usize) -> f64 {
    run(threads, |t, stop| {
        let mut h = a.handle(t);
        let mut n = 0u64;
        while !stop.load(Relaxed) {
            for _ in 0..256 {
                std::hint::black_box(a.next(&mut h));
            }
            n += 256;
        }
        n
    })
}

fn main() {
    println!("== 1. One index, three latching schemes: Mops/s, 65,536 keys in 4,096 leaves ==");
    println!("{:>12} {:>8} {:>8} {:>9} {:>9} {:>11}", "workload", "threads", "mutex", "leaf rw", "optimistic", "retries/op");
    let (m, rw, op) = (GlobalMutex::new(), LeafRw::new(), Optimistic::new());
    let keys = preload(&m);
    preload(&rw);
    preload(&op);
    for (name, hot, wp) in [("uniform r100", false, 0u64), ("uniform r95", false, 5), ("uniform r50", false, 50), ("hot80/1% r95", true, 5), ("hot80/1% r50", true, 50)] {
        for threads in [1usize, 4, 8] {
            let a = mixed(&m, &keys, hot, wp, threads);
            let b = mixed(&rw, &keys, hot, wp, threads);
            let before = op.retries.load(Relaxed);
            let c = mixed(&op, &keys, hot, wp, threads);
            let retries = op.retries.load(Relaxed) - before;
            println!("{:>12} {:>8} {:>8.1} {:>9.1} {:>9.1} {:>11.4}", name, threads, a, b, c, retries as f64 / (c * 1e6 * SECS));
        }
    }

    println!("\n== 2. Timestamp allocators: Mops/s ==");
    println!("{:>8} {:>10} {:>12} {:>12} {:>12}", "threads", "global", "leased 64", "sharded 4", "clock+id");
    for threads in [1usize, 2, 4, 8] {
        println!(
            "{:>8} {:>10.1} {:>12.1} {:>12.1} {:>12.1}",
            threads,
            stamps(&Global::new(), threads),
            stamps(&Leased::<64>::new(), threads),
            stamps(&Sharded::<4>::new(), threads),
            stamps(&Clock::new(), threads)
        );
    }

    println!("\n== 3. Which version does a snapshot see? ns per lookup, 4 M versions in total ==");
    println!("{:>8} {:>16} {:>16} {:>16} {:>16}", "chain", "list, new snap", "list, old snap", "array, new snap", "array, old snap");
    for len in [1usize, 4, 16, 64, 256, 1024] {
        let chains = (4_000_000 / len).max(1);
        let mut lists: Vec<ListChain> = (0..chains).map(|_| ListChain::default()).collect();
        let mut vecs: Vec<VecChain> = (0..chains).map(|_| VecChain::default()).collect();
        for ts in 1..=len as u64 {
            // grow every chain one version at a time, so nodes of one chain sit far apart in memory
            for c in 0..chains {
                lists[c].push(ts * 10, ts);
                vecs[c].push(ts * 10, ts);
            }
        }
        let mut cols = vec![];
        for snap_of in [|len: u64| len * 10, |_len: u64| 15u64] {
            let n = 400_000usize;
            let mut r = Rng(1);
            let t = Instant::now();
            let mut s = 0u64;
            for _ in 0..n {
                s += lists[r.below(chains as u64) as usize].visible(snap_of(len as u64)).unwrap_or(0);
            }
            cols.push(t.elapsed().as_nanos() as f64 / n as f64);
            std::hint::black_box(s);
        }
        for snap_of in [|len: u64| len * 10, |_len: u64| 15u64] {
            let n = 400_000usize;
            let mut r = Rng(1);
            let t = Instant::now();
            let mut s = 0u64;
            for _ in 0..n {
                s += vecs[r.below(chains as u64) as usize].visible(snap_of(len as u64)).unwrap_or(0);
            }
            cols.push(t.elapsed().as_nanos() as f64 / n as f64);
            std::hint::black_box(s);
        }
        println!("{:>8} {:>16.0} {:>16.0} {:>16.0} {:>16.0}", len, cols[0], cols[1], cols[2], cols[3]);
    }

    println!("\n== 4. Lock table: acquire and release one exclusive lock, Mops/s ==");
    println!("{:>8} {:>10} {:>10} {:>10} {:>10} {:>10}", "threads", "1 shard", "4", "16", "64", "256");
    for (name, keyspace) in [("uniform over 1 M keys", 1_000_000u64), ("hot: 64 keys", 64)] {
        println!("-- {name}");
        for threads in [1usize, 4, 8] {
            let mut row = vec![];
            for shards in [1usize, 4, 16, 64, 256] {
                let lt = LockTable::new(shards);
                row.push(run(threads, |t, stop| {
                    let mut r = Rng(t as u64 + 1);
                    let mut n = 0u64;
                    while !stop.load(Relaxed) {
                        let k = r.below(keyspace);
                        if lt.try_exclusive(k) {
                            lt.release_exclusive(k);
                        }
                        n += 1;
                    }
                    n
                }));
            }
            println!("{:>8} {:>10.1} {:>10.1} {:>10.1} {:>10.1} {:>10.1}", threads, row[0], row[1], row[2], row[3], row[4]);
        }
    }
}
