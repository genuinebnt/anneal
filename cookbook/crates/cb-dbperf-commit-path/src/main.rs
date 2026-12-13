//! `cargo run --release -p cb-dbperf-commit-path` (about 2 minutes; about 3 on macOS, where the commit tables run twice,
//! once with `F_FULLFSYNC` and once with plain `fsync`). Writes only under the temp directory.

use dbperf_commit::crc;
use dbperf_commit::log::{Log, Mode};
use dbperf_commit::record::*;
use dbperf_commit::sync::Sync as SyncCall;
use perf_measure::histogram::Histogram;
use perf_measure::rng::Rng;
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dbperf-commit-bench-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn us(n: u64) -> f64 {
    n as f64 / 1000.0
}

/// The calls priced in table 1, in column order. The first is no call at all.
fn calls() -> Vec<(&'static str, Option<SyncCall>)> {
    #[cfg(target_os = "macos")]
    return vec![
        ("no sync", None),
        ("fsync", Some(SyncCall::Fsync)),
        ("fdatasync", Some(SyncCall::Fdatasync)),
        ("F_BARRIERFSYNC", Some(SyncCall::Barrier)),
        ("F_FULLFSYNC", Some(SyncCall::Std)),
    ];
    #[cfg(not(target_os = "macos"))]
    return vec![("no sync", None), ("fdatasync", Some(SyncCall::Std)), ("fsync", Some(SyncCall::Fsync))];
}

fn price(d: &std::path::Path) {
    println!("== 1. One write then a sync, on this machine's disk: microseconds (median / p99), 400 each ==");
    print!("{:>8} {:>9}", "bytes", "layout");
    for (name, _) in calls() {
        print!(" {:>18}", name);
    }
    println!();
    for size in [512usize, 4096, 65536] {
        for (name, pre) in [("append", false), ("prealloc", true)] {
            print!("{:>8} {:>9}", size, name);
            for (_, call) in calls() {
                let f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(d.join("p")).unwrap();
                if pre {
                    f.write_all_at(&vec![0u8; 400 * size + 4096], 0).unwrap();
                    f.sync_all().unwrap();
                }
                let buf = vec![7u8; size];
                let mut h = Histogram::new();
                for i in 0..400u64 {
                    let t = Instant::now();
                    f.write_all_at(&buf, i * size as u64).unwrap();
                    if let Some(c) = call {
                        c.run(&f).unwrap();
                    }
                    h.record(t.elapsed().as_nanos() as u64);
                }
                print!(" {:>18}", format!("{:.1} / {:.1}", us(h.quantile(0.5)), us(h.quantile(0.99))));
            }
            println!();
        }
    }
}

struct Out {
    rate: f64,
    p50: u64,
    p99: u64,
    per_sync: f64,
}

fn closed_loop(sync: SyncCall, mode: Mode, threads: usize, nlogs: usize, secs: f64, d: &std::path::Path) -> Out {
    let logs: Vec<Arc<Log>> = (0..nlogs).map(|i| Arc::new(Log::create_synced(&d.join(format!("l{i}")), mode, 64 << 20, sync).unwrap())).collect();
    let stop = Arc::new(AtomicBool::new(false));
    let hs: Vec<_> = (0..threads)
        .map(|t| {
            let log = logs[t % nlogs].clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut h = Histogram::new();
                let mut r = Rng(t as u64 + 1);
                let mut p = [0u8; 128];
                while !stop.load(Ordering::Relaxed) {
                    p[0] = r.below(256) as u8;
                    let t0 = Instant::now();
                    log.commit(&p);
                    h.record(t0.elapsed().as_nanos() as u64);
                }
                h
            })
        })
        .collect();
    let t0 = Instant::now();
    std::thread::sleep(Duration::from_secs_f64(secs));
    stop.store(true, Ordering::Relaxed);
    let mut all = Histogram::new();
    for h in hs {
        all.merge(&h.join().unwrap());
    }
    let el = t0.elapsed().as_secs_f64();
    let syncs: u64 = logs.iter().map(|l| l.syncs.load(Ordering::Relaxed)).sum();
    Out { rate: all.len() as f64 / el, p50: all.quantile(0.5), p99: all.quantile(0.99), per_sync: all.len() as f64 / syncs.max(1) as f64 }
}

/// Tables 2 to 4: commit strategies, the group window and parallel logs, all waiting for `sync`.
fn commit_tables(sync: SyncCall, d: &std::path::Path) {
    println!("\n== 2. Commit strategies, 128-byte records, 1.5 s each: commits/s, p50 and p99 in microseconds, commits per sync ==");
    println!("{:>8} {:>16} {:>10} {:>9} {:>9} {:>12}", "threads", "strategy", "commits/s", "p50 us", "p99 us", "commits/sync");
    let strategies: [(&str, Mode); 4] = [
        ("sync each", Mode::SyncEach),
        ("group, no wait", Mode::Group { window: Duration::ZERO }),
        ("group, 100 us", Mode::Group { window: Duration::from_micros(100) }),
        ("group, 1 ms", Mode::Group { window: Duration::from_millis(1) }),
    ];
    for threads in [1usize, 4, 16, 64] {
        for (name, m) in strategies {
            let o = closed_loop(sync, m, threads, 1, 1.5, d);
            println!("{:>8} {:>16} {:>10.0} {:>9.0} {:>9.0} {:>12.1}", threads, name, o.rate, us(o.p50), us(o.p99), o.per_sync);
        }
    }

    println!("\n== 3. Window sweep at 16 threads ==");
    println!("{:>10} {:>10} {:>9} {:>9} {:>12}", "window us", "commits/s", "p50 us", "p99 us", "commits/sync");
    for w in [0u64, 50, 200, 1000, 4000] {
        let o = closed_loop(sync, Mode::Group { window: Duration::from_micros(w) }, 16, 1, 1.5, d);
        println!("{:>10} {:>10.0} {:>9.0} {:>9.0} {:>12.1}", w, o.rate, us(o.p50), us(o.p99), o.per_sync);
    }

    println!("\n== 4. Parallel log files, 16 threads, group commit with no wait ==");
    println!("{:>6} {:>10} {:>9} {:>9}", "logs", "commits/s", "p50 us", "p99 us");
    for n in [1usize, 2, 4] {
        let o = closed_loop(sync, Mode::Group { window: Duration::ZERO }, 16, n, 1.5, d);
        println!("{:>6} {:>10.0} {:>9.0} {:>9.0}", n, o.rate, us(o.p50), us(o.p99));
    }
}

fn main() {
    let d = dir();
    price(&d);

    commit_tables(SyncCall::Std, &d);
    if cfg!(target_os = "macos") {
        println!("\n---- The same three tables with plain fsync, which on macOS is not durable ----");
        commit_tables(SyncCall::Fsync, &d);
    }

    println!("\n== 5. Record format cost: encode one record, ns and GB/s, 200000 records each ==");
    println!("{:>9} {:>20} {:>20} {:>20}", "payload", "no checksum", "crc32 bytewise", "crc32 slice-by-8");
    for size in [128usize, 1024, 8192] {
        let p = vec![9u8; size];
        let mut cols = Vec::new();
        for cs in [Checksum::None, Checksum::Bytewise, Checksum::Slice8] {
            let n = 200_000 / (size / 128).max(1);
            let mut out = Vec::with_capacity(size + 64);
            let t = Instant::now();
            let mut acc = 0usize;
            for i in 0..n {
                out.clear();
                encode(&mut out, i as u64, &p, cs);
                acc += out.len();
            }
            let el = t.elapsed().as_nanos() as f64;
            std::hint::black_box(acc);
            cols.push(format!("{:.0} ns, {:.2} GB/s", el / n as f64, (n * size) as f64 / el));
        }
        println!("{:>9} {:>20} {:>20} {:>20}", size, cols[0], cols[1], cols[2]);
    }
    let big = vec![5u8; 1 << 20];
    let t = Instant::now();
    std::hint::black_box(crc::slice8(0, &big));
    println!("(slice-by-8 over 1 MiB once: {:.2} GB/s)", (1 << 20) as f64 / t.elapsed().as_nanos() as f64);
    let _ = std::fs::remove_dir_all(&d);
}
