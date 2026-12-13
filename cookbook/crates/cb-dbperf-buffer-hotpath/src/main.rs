//! `cargo run --release -p cb-dbperf-buffer-hotpath` (about 2 minutes).

use dbperf_buffer::atomics::{self, Add};
use dbperf_buffer::evict::*;
use dbperf_buffer::pools::*;
use dbperf_buffer::scan::simulate;
use dbperf_buffer::usl;
use perf_measure::rng::Rng;
use std::hint::black_box;
use std::time::Instant;

fn throughput(p: &dyn Pool, threads: usize, hot: bool, pages: usize, ops: usize) -> f64 {
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            s.spawn(move || {
                let mut rng = Rng(t as u64 + 1);
                let mut acc = 0u64;
                for _ in 0..ops {
                    let pid = if hot && rng.below(10) < 8 { rng.below(8) as usize } else { rng.below(pages as u64) as usize };
                    acc = acc.wrapping_add(p.read_header(pid));
                }
                black_box(acc);
            });
        }
    });
    (threads * ops) as f64 / start.elapsed().as_secs_f64() / 1e6 // Mops/s
}

/// Thread counts for the curves: 10 and 12 only where the machine has that many cores (the M4 Pro has 8 fast and 4 slow).
fn thread_counts() -> Vec<usize> {
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut v = vec![1, 2, 4, 8];
    v.extend([10, 12].into_iter().filter(|&n| n <= cpus));
    v
}

/// Fixes per second with whole-page reads, as GB/s over all threads.
fn scan_gbs(p: &dyn Pool, threads: usize, pages: usize, words: usize, ops: usize) -> f64 {
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            s.spawn(move || {
                let mut rng = Rng(t as u64 + 1);
                let mut acc = 0u64;
                for _ in 0..ops {
                    acc = acc.wrapping_add(p.scan_page(rng.below(pages as u64) as usize));
                }
                black_box(acc);
            });
        }
    });
    (threads * ops * words * 8) as f64 / start.elapsed().as_secs_f64() / 1e9
}

fn page_size_table() {
    const BYTES: usize = 64 << 20;
    println!("\n== Frame size, 64 MiB of frames: 4 KiB against 16 KiB pages ==");
    println!("{:<32} {:>5} {:>12} {:>12} {:>12} {:>12}", "path", "page", "fix 1 thr", "fix 8 thr", "scan 1 thr", "scan 8 thr");
    println!("{:<32} {:>5} {:>12} {:>12} {:>12} {:>12}", "", "", "Mops/s", "Mops/s", "GB/s", "GB/s");
    for kib in [4usize, 16] {
        let (words, pages) = (kib * 128, BYTES / (kib * 1024));
        let paths: [Box<dyn Pool>; 3] = [Box::new(Partitioned::with_page(pages, words)), Box::new(PinWord::with_page(pages, words)), Box::new(Optimistic::with_page(pages, words))];
        for p in &paths {
            let ops = (512 << 20) / (kib * 1024); // 512 MiB read per thread
            println!(
                "{:<32} {:>5} {:>12.1} {:>12.1} {:>12.1} {:>12.1}",
                p.name(),
                format!("{kib}K"),
                throughput(&**p, 1, false, pages, 1_000_000),
                throughput(&**p, 8, false, pages, 1_000_000),
                scan_gbs(&**p, 1, pages, words, ops),
                scan_gbs(&**p, 8, pages, words, ops)
            );
        }
    }
}

fn atomic_table() {
    let threads = thread_counts();
    for shared in [true, false] {
        println!("\n== One atomic add, {}: ns per add as each thread sees it ==", if shared { "all threads on one counter" } else { "each thread on its own line" });
        print!("{:<28}", "instruction");
        for &t in &threads {
            print!(" {:>8}", format!("{t} thr"));
        }
        println!();
        for kind in Add::all() {
            print!("{:<28}", kind.name());
            for &t in &threads {
                print!(" {:>8.2}", atomics::run(kind, t, shared, 2_000_000).0);
            }
            println!();
        }
    }
}

fn main() {
    let pages = 4096;
    let make: [fn(usize) -> Box<dyn Pool>; 4] = [|n| Box::new(Global::new(n)), |n| Box::new(Partitioned::new(n)), |n| Box::new(PinWord::new(n)), |n| Box::new(Optimistic::new(n))];
    for (hot, label) in [(false, "uniform over 4,096 pages"), (true, "skewed: 80% of reads hit 8 pages (the roots of an index)")] {
        let threads = thread_counts();
        println!("\n== Hit path throughput, {label}: million reads per second, total ==");
        print!("{:<32}", "path");
        for &t in &threads {
            print!(" {:>8}", format!("{t} thr"));
        }
        println!("   {:>8} {:>8}", "sigma", "kappa");
        let mut per_fix = vec![];
        for m in make {
            let p = m(pages);
            let rows: Vec<(f64, f64)> = threads.iter().map(|&t| (t as f64, throughput(&*p, t, hot, pages, 1_000_000))).collect();
            let (sigma, kappa) = usl::fit(&rows).unwrap_or((f64::NAN, f64::NAN));
            print!("{:<32}", p.name());
            for r in &rows {
                print!(" {:>8.1}", r.1);
            }
            println!("   {:>8.3} {:>8.4}", sigma, kappa);
            per_fix.push((p.name(), rows.iter().map(|&(n, mops)| n * 1000.0 / mops).collect::<Vec<f64>>()));
        }
        println!("-- the same as ns per fix, as one thread sees it");
        for (name, ns) in per_fix {
            print!("{:<32}", name);
            for v in ns {
                print!(" {:>8.1}", v);
            }
            println!();
        }
    }
    println!("(sigma and kappa are the universal scalability law's contention and coherency terms; thread counts above the number of cores are oversubscribed)");
    page_size_table();
    atomic_table();

    println!("\n== Batched eviction: write calls for a workload that dirties runs of neighbouring pages (pool of 256 frames, 100,000 page writes) ==");
    println!("{:>6} {:>12} {:>14} {:>14} {:>10}", "batch", "write calls", "pages written", "evict rounds", "hit rate");
    for batch in [1usize, 4, 16, 64] {
        let mut p = EvictPool::new(256, batch, 200_000);
        let mut rng = Rng(5);
        let mut pid = 0usize;
        for i in 0..100_000u64 {
            // Mostly a moving sequential write front, sometimes a random page.
            if rng.below(10) == 0 { p.write(rng.below(200_000) as usize, i) } else { p.write(pid, i); pid = (pid + 1) % 200_000; }
        }
        let s = p.stats;
        println!("{:>6} {:>12} {:>14} {:>14} {:>9.1}%", batch, s.write_calls, s.pages_written, s.eviction_rounds, 100.0 * s.hits as f64 / (s.hits + s.misses) as f64);
    }

    println!("\n== Scan resistance: hit rate of a 150-page hot set while 20,000 scan pages stream through a 200-frame pool ==");
    println!("{:<28} {:>10}", "policy", "hot hits");
    for (name, ring) in [("clock only", None), ("clock + 32-frame scan ring", Some(32))] {
        let r = simulate(200, 150, 20_000, 500, ring);
        println!("{:<28} {:>9.1}%", name, 100.0 * r.hot_hit_rate());
    }
}
