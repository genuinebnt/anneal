//! `cargo run --release -p cb-dbperf-buffer-hotpath` (about 60 seconds).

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

fn main() {
    let pages = 4096;
    let make: [fn(usize) -> Box<dyn Pool>; 4] = [|n| Box::new(Global::new(n)), |n| Box::new(Partitioned::new(n)), |n| Box::new(PinWord::new(n)), |n| Box::new(Optimistic::new(n))];
    for (hot, label) in [(false, "uniform over 4,096 pages"), (true, "skewed: 80% of reads hit 8 pages (the roots of an index)")] {
        println!("\n== Hit path throughput, {label}: million reads per second, total ==");
        println!("{:<32} {:>8} {:>8} {:>8} {:>8}   {:>8} {:>8}", "path", "1 thr", "2 thr", "4 thr", "8 thr", "sigma", "kappa");
        for m in make {
            let p = m(pages);
            let rows: Vec<(f64, f64)> = [1usize, 2, 4, 8].iter().map(|&t| (t as f64, throughput(&*p, t, hot, pages, 1_000_000 / if t > 2 { 1 } else { 1 }))).collect();
            let (sigma, kappa) = usl::fit(&rows).unwrap_or((f64::NAN, f64::NAN));
            println!("{:<32} {:>8.1} {:>8.1} {:>8.1} {:>8.1}   {:>8.3} {:>8.4}", p.name(), rows[0].1, rows[1].1, rows[2].1, rows[3].1, sigma, kappa);
        }
    }
    println!("(the VM has 4 vCPUs, so the 8-thread column is oversubscribed; sigma and kappa are the universal scalability law's contention and coherency terms, fitted to four points)");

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
