//! `cargo run --release -p cb-dbperf-memory-contexts` (about 1 minute). The counting allocator adds one thread-local add per
//! allocation to every row that allocates, about 1 to 2 ns.

use dbperf_mem::arena::Arena;
use dbperf_mem::layouts::*;
use dbperf_mem::padded::Padded;
use dbperf_mem::result::*;
use dbperf_workbench::{data, query::*};
use perf_measure::alloc::{measure, CountingAlloc};
use perf_measure::rng::Rng;
use std::hint::black_box;
use perf_measure::harness::{bench, Config};
use perf_measure::stats::summarize;
use std::time::{Duration, Instant};

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

fn strings(n: usize) -> Vec<Vec<u8>> {
    let mut r = Rng(1);
    (0..n).map(|_| (0..8 + r.below(57)).map(|_| r.below(256) as u8).collect()).collect()
}

fn main() {
    println!("== 1. 2 M strings of 8 to 64 bytes: build, scan and drop, ns per string ==");
    let data = strings(2_000_000);
    let refs: Vec<&[u8]> = data.iter().map(|v| &v[..]).collect();
    let n = refs.len() as f64;
    println!("{:>16} {:>9} {:>9} {:>9} {:>14} {:>12}", "layout", "build", "scan", "drop", "allocations", "bytes (MiB)");
    macro_rules! row {
        ($name:expr, $build:expr, $v:ident, $i:ident => $get:expr) => {{
            let t = Instant::now();
            let ((v, c), _) = (measure(|| $build), ());
            let build = t.elapsed().as_nanos() as f64 / n;
            let t = Instant::now();
            let mut s = 0u64;
            for i in 0..refs.len() {
                let x: &[u8] = {
                    let $v = &v;
                    let $i = i;
                    $get
                };
                s += x[0] as u64 + x.len() as u64;
            }
            black_box(s);
            let scan = t.elapsed().as_nanos() as f64 / n;
            let t = Instant::now();
            drop(v);
            let dr = t.elapsed().as_nanos() as f64 / n;
            println!("{:>16} {:>9.1} {:>9.1} {:>9.1} {:>14} {:>12.1}", $name, build, scan, dr, c.allocs, c.bytes as f64 / 1048576.0);
        }};
    }
    row!("box per string", boxed(&refs), v, i => v.get(i));
    row!("arena, 1 MiB", in_arena(&refs, 1 << 20), v, i => v.get(i));
    row!("packed + offsets", packed(&refs), v, i => v.get(i));

    println!("\n== 1b. Copy 2 M strings into one buffer: an exact copy against 16-byte steps over padded buffers, ns per string ==");
    println!("{:>16} {:>10} {:>10}", "lengths", "exact", "over-copy");
    let mut r = Rng(5);
    for (label, lo, hi) in [("1 to 15", 1u64, 15u64), ("8 to 64", 8, 64), ("all 8", 8, 8)] {
        let items: Vec<Vec<u8>> = (0..2_000_000).map(|_| (0..lo + r.below(hi - lo + 1)).map(|i| i as u8).collect()).collect();
        let refs: Vec<&[u8]> = items.iter().map(|v| &v[..]).collect();
        let p = Padded::new(&refs);
        let mut out = Vec::with_capacity(refs.iter().map(|s| s.len()).sum::<usize>() + 16);
        let cfg = Config { warmup: Duration::from_millis(100), samples: 10, target_sample: Duration::from_millis(40) };
        let exact = bench(&cfg, || {
            out.clear();
            for i in 0..p.len() {
                p.append_exact(i, &mut out);
            }
            out.len()
        });
        let over = bench(&cfg, || {
            out.clear();
            for i in 0..p.len() {
                p.append_overcopy(i, &mut out);
            }
            out.len()
        });
        let per = |m: &perf_measure::harness::Measurement| summarize(&m.ns_per_iter).median / p.len() as f64;
        println!("{:>16} {:>10.2} {:>10.2}", label, per(&exact), per(&over));
    }

    println!("\n== 2. A zeroed scratch buffer per batch, every 4 KiB page touched: microseconds per batch ==");
    println!("{:>10} {:>14} {:>14}", "size", "fresh (calloc)", "reused (fill)");
    for size in [4usize << 10, 64 << 10, 256 << 10, 1 << 20, 16 << 20, 64 << 20] {
        let reps = (256 << 20) / size.max(1 << 16);
        let t = Instant::now();
        for _ in 0..reps {
            let mut v = vec![0u8; size];
            let mut i = 0;
            while i < size {
                v[i] = 1;
                i += 4096;
            }
            black_box(&v);
        }
        let fresh = t.elapsed().as_nanos() as f64 / reps as f64 / 1000.0;
        let mut v = vec![0u8; size];
        let t = Instant::now();
        for _ in 0..reps {
            v.fill(0);
            let mut i = 0;
            while i < size {
                v[i] = 1;
                i += 4096;
            }
            black_box(&v);
        }
        let reused = t.elapsed().as_nanos() as f64 / reps as f64 / 1000.0;
        println!("{:>10} {:>14.1} {:>14.1}", format!("{} KiB", size >> 10), fresh, reused);
    }

    println!("\n== 3. 4 M boxes of 64 bytes: freed by the thread that allocated them, or by another: ns per box ==");
    let m = 4_000_000usize;
    let t = Instant::now();
    {
        let mut keep: Vec<Box<[u8; 64]>> = Vec::with_capacity(1024);
        for i in 0..m {
            keep.push(Box::new([i as u8; 64]));
            if keep.len() == 1024 {
                keep.clear();
            }
        }
    }
    println!("{:>26}: {:.1}", "same thread", t.elapsed().as_nanos() as f64 / m as f64);
    let t = Instant::now();
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<Box<[u8; 64]>>>(64);
    let consumer = std::thread::spawn(move || {
        let mut n = 0;
        while let Ok(b) = rx.recv() {
            n += b.len();
            drop(b);
        }
        n
    });
    let mut batch = Vec::with_capacity(1024);
    for i in 0..m {
        batch.push(Box::new([i as u8; 64]));
        if batch.len() == 1024 {
            tx.send(std::mem::replace(&mut batch, Vec::with_capacity(1024))).unwrap();
        }
    }
    drop(tx);
    black_box(consumer.join().unwrap());
    println!("{:>26}: {:.1}", "freed by another thread", t.elapsed().as_nanos() as f64 / m as f64);

    println!("\n== 4. Result path, 1 M rows with a 8 to 64 byte name: ns per row and allocations ==");
    let names = &refs[..1_000_000];
    let ids: Vec<u64> = (0..names.len() as u64).collect();
    let src = Source { ids: &ids, names };
    let mut a = Vec::new();
    let (_, ca) = measure(|| clone_then_serialize(&src, &mut a));
    let t = Instant::now();
    for _ in 0..5 {
        let mut o = Vec::new();
        clone_then_serialize(&src, &mut o);
        black_box(&o);
    }
    let t_clone = t.elapsed().as_nanos() as f64 / 5.0 / 1e6;
    let mut out = Vec::with_capacity(a.len());
    let (_, cb) = measure(|| borrowed(&src, &mut out));
    let t = Instant::now();
    for _ in 0..5 {
        out.clear();
        borrowed(&src, &mut out);
        black_box(&out);
    }
    let t_bor = t.elapsed().as_nanos() as f64 / 5.0 / 1e6;
    assert_eq!(a, out);
    println!("{:>26} {:>9} {:>14}", "path", "ns/row", "allocations");
    println!("{:>26} {:>9.1} {:>14}", "clone, then serialize", t_clone, ca.allocs);
    println!("{:>26} {:>9.1} {:>14}", "serialize borrowed, reused", t_bor, cb.allocs);

    println!("\n== 5. Allocations in the four workbench query versions (200 k orders): count and MiB requested ==");
    let c = data::customers(20_000);
    let o = data::orders(200_000, &c);
    let _ = Arena::new(64); // keep the arena type linked into the binary for the doc build
    println!("{:>22} {:>12} {:>12}", "version", "allocations", "MiB");
    type Q = fn(&dbperf_workbench::data::Orders, &dbperf_workbench::data::Customers, u32, u32) -> (Out, Stages);
    let vs: [(&str, Q); 4] = [("v0 rows + std maps", v0_rows_std), ("v1 columns", v1_columns), ("v2 flat join", v2_flat_join), ("v3 fused", v3_fused)];
    for (name, f) in vs {
        let (_, cn) = measure(|| f(&o, &c, 1000, 1900));
        println!("{:>22} {:>12} {:>12.1}", name, cn.allocs, cn.bytes as f64 / 1048576.0);
    }
}
