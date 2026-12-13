//! `cargo run --release -p cb-dbperf-direct-io` (about 1 to 2 minutes). Writes a 1 GiB file under the temp directory.
//! Linux measures `O_DIRECT`; macOS measures `F_NOCACHE` with reads completed through `kqueue`.

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    println!("this crate's measurements need O_DIRECT (Linux) or F_NOCACHE (macOS)");
}

#[cfg(target_os = "macos")]
fn main() {
    macos::run()
}

#[cfg(target_os = "macos")]
mod macos {
    use dbperf_dio::mac::*;
    use perf_measure::histogram::Histogram;
    use perf_measure::rng::Rng;
    use std::fs::{File, OpenOptions};
    use std::os::unix::fs::FileExt;
    use std::path::Path;
    use std::time::{Duration, Instant};

    const SIZE: u64 = 1 << 30;
    const BLOCK: usize = 16384; // the page of Apple silicon

    fn us(n: u64) -> f64 {
        n as f64 / 1000.0
    }

    /// Closed-loop random block reads by `threads` threads for `secs`: (ops per second, p50 ns, p99 ns).
    fn random_reads(f: &File, block: usize, threads: usize, secs: f64) -> (f64, u64, u64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        let mut all = Histogram::new();
        std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads)
                .map(|t| {
                    s.spawn(move || {
                        let mut r = Rng(t as u64 * 77 + 5);
                        let mut buf = AlignedBuf::new(block);
                        let mut h = Histogram::new();
                        let nblk = SIZE / block as u64;
                        while Instant::now() < end {
                            let off = r.below(nblk) * block as u64;
                            let t0 = Instant::now();
                            f.read_exact_at(&mut buf.as_mut_slice()[..block], off).unwrap();
                            h.record(t0.elapsed().as_nanos() as u64);
                        }
                        h
                    })
                })
                .collect();
            for h in hs {
                all.merge(&h.join().unwrap());
            }
        });
        (all.len() as f64 / secs, all.quantile(0.5), all.quantile(0.99))
    }

    /// The same load from one thread with `depth` reads in flight through a kqueue. Latency is submit to collection.
    fn ring_reads(f: &File, block: usize, depth: usize, secs: f64) -> (f64, u64, u64) {
        let mut ring = Ring::new(f, depth, block).unwrap();
        let (mut r, nblk) = (Rng(5), SIZE / block as u64);
        let mut started = vec![Instant::now(); depth];
        let mut h = Histogram::new();
        let end = Instant::now() + Duration::from_secs_f64(secs);
        for slot in 0..depth {
            started[slot] = Instant::now();
            ring.submit(slot, r.below(nblk) * block as u64).unwrap();
        }
        while ring.in_flight() > 0 {
            let done = ring.wait().unwrap();
            let now = Instant::now();
            h.record((now - started[done.slot]).as_nanos() as u64);
            if now < end {
                started[done.slot] = now;
                ring.submit(done.slot, r.below(nblk) * block as u64).unwrap();
            }
        }
        (h.len() as f64 / secs, h.quantile(0.5), h.quantile(0.99))
    }

    /// Sequential read of the whole file by `threads` threads, each on its own contiguous part: GB/s.
    fn seq_read(f: &File, block: usize, threads: usize) -> f64 {
        let t0 = Instant::now();
        let part = SIZE / threads as u64;
        std::thread::scope(|s| {
            for t in 0..threads {
                s.spawn(move || {
                    let mut buf = AlignedBuf::new(block);
                    let (mut off, end) = (t as u64 * part, (t as u64 + 1) * part);
                    let mut sum = 0u64;
                    while off < end {
                        f.read_exact_at(&mut buf.as_mut_slice()[..block], off).unwrap();
                        sum += buf.as_slice()[0] as u64;
                        off += block as u64;
                    }
                    std::hint::black_box(sum);
                });
            }
        });
        SIZE as f64 / t0.elapsed().as_secs_f64() / 1e9
    }

    fn row(name: &str, r: (f64, u64, u64)) {
        println!("{:>34} {:>10.0} {:>9.1} {:>9.1}", name, r.0, us(r.1), us(r.2));
    }

    fn cached(p: &Path) -> String {
        let (r, n) = resident_pages(p).unwrap();
        format!("{r} of {n} pages in memory")
    }

    pub fn run() {
        let d = std::env::temp_dir().join(format!("dbperf-dio-bench-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("data");
        make_file_uncached(&p, SIZE).unwrap();
        let buffered = File::open(&p).unwrap();
        let uncached = open_uncached_read(&p).unwrap();

        println!("== 1. Random reads from a 1 GiB file, closed loop, 1 s each ==");
        println!("{:>34} {:>10} {:>9} {:>9}", "path", "reads/s", "p50 us", "p99 us");
        for block in [4096usize, BLOCK] {
            println!("-- {} KiB blocks", block >> 10);
            evict(&p).unwrap();
            println!("(after eviction: {})", cached(&p));
            row("buffered, cold, 1 thread", random_reads(&buffered, block, 1, 1.0));
            std::hint::black_box(seq_read(&buffered, 1 << 20, 1)); // pull the whole file into the cache
            row("buffered, warm, 1 thread", random_reads(&buffered, block, 1, 1.0));
            row("buffered, warm, 4 threads", random_reads(&buffered, block, 4, 1.0));
            row("F_NOCACHE, file still cached", random_reads(&uncached, block, 1, 1.0));
            evict(&p).unwrap();
            println!("(after eviction: {})", cached(&p));
            for q in [1usize, 2, 4, 8, 16, 32] {
                row(&format!("F_NOCACHE, {q} threads"), random_reads(&uncached, block, q, 1.0));
            }
            for q in [1usize, 2, 4, 8, 16, 32] {
                row(&format!("F_NOCACHE, kqueue depth {q}"), ring_reads(&uncached, block, q, 1.0));
            }
            println!("(after the uncached reads: {})", cached(&p));
        }
        println!("kqueue EVFILT_READ on the file before any read: ready, {} bytes", readable_bytes(&uncached).unwrap());

        println!("\n== 2. Random reads by block size, F_NOCACHE, 8 threads ==");
        println!("{:>10} {:>10} {:>10}", "block", "reads/s", "MB/s");
        evict(&p).unwrap();
        for b in [4096usize, 16384, 65536, 262144] {
            let r = random_reads(&uncached, b, 8, 1.0);
            println!("{:>10} {:>10.0} {:>10.0}", b, r.0, r.0 * b as f64 / 1e6);
        }

        println!("\n== 3. Sequential read of 1 GiB: GB/s ==");
        println!("{:>34} {:>8}", "path", "GB/s");
        evict(&p).unwrap();
        println!("{:>34} {:>8.2}", "buffered, cold, 1 MiB reads", seq_read(&buffered, 1 << 20, 1));
        println!("{:>34} {:>8.2}", "buffered, warm, 1 MiB reads", seq_read(&buffered, 1 << 20, 1));
        evict(&p).unwrap();
        for b in [4096usize, 16384, 65536, 1 << 20, 8 << 20] {
            println!("{:>34} {:>8.2}", format!("F_NOCACHE, 1 thread, {} KiB", b >> 10), seq_read(&uncached, b, 1));
        }
        for t in [2usize, 4] {
            println!("{:>34} {:>8.2}", format!("F_NOCACHE, {t} threads, 1 MiB"), seq_read(&uncached, 1 << 20, t));
        }

        println!("\n== 4. 64 KiB writes, 300 each: microseconds (median / p99) ==");
        println!("{:>34} {:>18} {:>9}", "path", "median / p99", "durable");
        let n = 300u64;
        let payload = {
            let mut b = AlignedBuf::new(65536);
            fill_pattern(b.as_mut_slice(), 0);
            b
        };
        type After = fn(&File) -> std::io::Result<()>;
        let nothing: After = |_| Ok(());
        let modes: [(&str, bool, bool, After, &str); 6] = [
            ("buffered write + fsync", false, false, plain_fsync, "no"),
            ("buffered write + F_BARRIERFSYNC", false, false, barrier_fsync, "no"),
            ("buffered write + F_FULLFSYNC", false, false, File::sync_data, "yes"),
            ("F_NOCACHE, no sync", true, false, nothing, "no"),
            ("F_NOCACHE | O_DSYNC", true, true, nothing, "no"),
            ("F_NOCACHE + F_FULLFSYNC", true, false, File::sync_data, "yes"),
        ];
        for (name, nocache, dsync, after, durable) in modes {
            let w = d.join("w");
            let f = if nocache {
                open_uncached_write(&w, dsync).unwrap()
            } else {
                OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&w).unwrap()
            };
            // Preallocate, so that no write changes the file's size.
            f.set_len(0).unwrap();
            f.write_all_at(&vec![0u8; (n as usize) * 65536][..], 0).unwrap();
            f.sync_all().unwrap();
            let mut h = Histogram::new();
            for i in 0..n {
                let t0 = Instant::now();
                f.write_all_at(&payload.as_slice()[..65536], i * 65536).unwrap();
                after(&f).unwrap();
                h.record(t0.elapsed().as_nanos() as u64);
            }
            println!("{:>34} {:>10.1} / {:<8.1} {:>6}", name, us(h.quantile(0.5)), us(h.quantile(0.99)), durable);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(target_os = "linux")]
fn main() {
    linux::run()
}

#[cfg(target_os = "linux")]
mod linux {
    use dbperf_dio::dio::*;
    use perf_measure::histogram::Histogram;
    use perf_measure::rng::Rng;
    use std::fs::{File, OpenOptions};
    use std::os::unix::fs::FileExt;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    const SIZE: u64 = 1 << 30;

    fn us(n: u64) -> f64 {
        n as f64 / 1000.0
    }

    fn drop_caches() -> bool {
        // needs root; a failure just means the "cold" rows are not cold
        std::fs::write("/proc/sys/vm/drop_caches", "3").is_ok()
    }

    /// Closed-loop random block reads by `threads` threads for `secs`: (ops per second, p50 ns, p99 ns).
    fn random_reads(f: &Arc<File>, block: usize, threads: usize, secs: f64) -> (f64, u64, u64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let f = f.clone();
                std::thread::spawn(move || {
                    let mut r = Rng(t as u64 * 77 + 5);
                    let mut buf = AlignedBuf::new(block);
                    let mut h = Histogram::new();
                    let nblk = SIZE / block as u64;
                    while Instant::now() < end {
                        let off = r.below(nblk) * block as u64;
                        let t0 = Instant::now();
                        f.read_exact_at(&mut buf.as_mut_slice()[..block], off).unwrap();
                        h.record(t0.elapsed().as_nanos() as u64);
                    }
                    h
                })
            })
            .collect();
        let mut all = Histogram::new();
        for h in hs {
            all.merge(&h.join().unwrap());
        }
        (all.len() as f64 / secs, all.quantile(0.5), all.quantile(0.99))
    }

    /// Sequential read of the whole file by `threads` threads, each on its own contiguous part: GB/s.
    fn seq_read(f: &Arc<File>, block: usize, threads: usize) -> f64 {
        let t0 = Instant::now();
        let part = SIZE / threads as u64;
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let f = f.clone();
                std::thread::spawn(move || {
                    let mut buf = AlignedBuf::new(block);
                    let (mut off, end) = (t as u64 * part, (t as u64 + 1) * part);
                    let mut sum = 0u64;
                    while off < end {
                        f.read_exact_at(&mut buf.as_mut_slice()[..block], off).unwrap();
                        sum += buf.as_slice()[0] as u64;
                        off += block as u64;
                    }
                    sum
                })
            })
            .collect();
        let s: u64 = hs.into_iter().map(|h| h.join().unwrap()).sum();
        std::hint::black_box(s);
        SIZE as f64 / t0.elapsed().as_secs_f64() / 1e9
    }

    pub fn run() {
        let d = std::env::temp_dir().join(format!("dbperf-dio-bench-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("data");
        make_file(&p, SIZE).unwrap();
        let can_drop = drop_caches();
        let buffered = Arc::new(OpenOptions::new().read(true).open(&p).unwrap());
        let direct = match open_direct_read(&p) {
            Ok(f) => Arc::new(f),
            Err(e) => {
                println!("O_DIRECT refused here ({e}); nothing to measure");
                return;
            }
        };
        println!("(page cache dropped before the cold rows: {})\n", if can_drop { "yes" } else { "NO, cold rows are warm" });

        println!("== 1. Random 4 KiB reads from a 1 GiB file, closed loop, 1 s each ==");
        println!("{:>28} {:>10} {:>9} {:>9}", "path", "reads/s", "p50 us", "p99 us");
        drop_caches();
        let r = random_reads(&buffered, 4096, 1, 1.0);
        println!("{:>28} {:>10.0} {:>9.1} {:>9.1}", "buffered, cold, 1 thread", r.0, us(r.1), us(r.2));
        std::hint::black_box(seq_read(&buffered, 1 << 20, 1)); // pull the whole file into the cache
        let r = random_reads(&buffered, 4096, 1, 1.0);
        println!("{:>28} {:>10.0} {:>9.1} {:>9.1}", "buffered, warm, 1 thread", r.0, us(r.1), us(r.2));
        let r = random_reads(&buffered, 4096, 4, 1.0);
        println!("{:>28} {:>10.0} {:>9.1} {:>9.1}", "buffered, warm, 4 threads", r.0, us(r.1), us(r.2));
        for q in [1usize, 2, 4, 8, 16, 32] {
            let r = random_reads(&direct, 4096, q, 1.0);
            println!("{:>28} {:>10.0} {:>9.1} {:>9.1}", format!("direct, queue depth {q}"), r.0, us(r.1), us(r.2));
        }

        println!("\n== 2. Random reads by block size, direct, 8 threads ==");
        println!("{:>10} {:>10} {:>10}", "block", "reads/s", "MB/s");
        for b in [4096usize, 16384, 65536, 262144] {
            let r = random_reads(&direct, b, 8, 1.0);
            println!("{:>10} {:>10.0} {:>10.0}", b, r.0, r.0 * b as f64 / 1e6);
        }

        println!("\n== 3. Sequential read of 1 GiB: GB/s ==");
        println!("{:>34} {:>8}", "path", "GB/s");
        drop_caches();
        println!("{:>34} {:>8.2}", "buffered, cold, 1 MiB reads", seq_read(&buffered, 1 << 20, 1));
        println!("{:>34} {:>8.2}", "buffered, warm, 1 MiB reads", seq_read(&buffered, 1 << 20, 1));
        for b in [4096usize, 65536, 1 << 20, 8 << 20] {
            println!("{:>34} {:>8.2}", format!("direct, 1 thread, {} KiB", b >> 10), seq_read(&direct, b, 1));
        }
        for t in [2usize, 4] {
            println!("{:>34} {:>8.2}", format!("direct, {t} threads, 1 MiB"), seq_read(&direct, 1 << 20, t));
        }

        println!("\n== 4. Durable 64 KiB writes, 300 each: microseconds (median / p99) ==");
        println!("{:>30} {:>16}", "path", "median / p99");
        let n = 300u64;
        let payload = {
            let mut b = AlignedBuf::new(65536);
            fill_pattern(b.as_mut_slice(), 0);
            b
        };
        let modes: [(&str, bool, bool, bool); 4] = [
            ("buffered write + fdatasync", false, false, true),
            ("O_DIRECT, no sync", true, false, false),
            ("O_DIRECT + fdatasync", true, false, true),
            ("O_DIRECT | O_DSYNC", true, true, false),
        ];
        for (name, direct_flag, dsync, sync_after) in modes {
            let f = if direct_flag {
                open_direct_write(&d.join("w"), dsync).unwrap()
            } else {
                OpenOptions::new().read(true).write(true).create(true).open(d.join("w")).unwrap()
            };
            f.set_len(0).unwrap();
            f.write_all_at(&vec![0u8; (n as usize) * 65536][..], 0).unwrap_or(());
            f.sync_all().unwrap();
            let mut h = Histogram::new();
            for i in 0..n {
                let t0 = Instant::now();
                f.write_all_at(payload.as_slice(), i * 65536).unwrap();
                if sync_after {
                    f.sync_data().unwrap();
                }
                h.record(t0.elapsed().as_nanos() as u64);
            }
            println!("{:>30} {:>8.1} / {:.1}", name, us(h.quantile(0.5)), us(h.quantile(0.99)));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
