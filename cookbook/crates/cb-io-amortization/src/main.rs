//! Every table of the lab. `cargo run --release -p cb-io-amortization` (about 1 minute). Linux only.

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("This lab uses Linux system calls; run it on Linux.");
}

#[cfg(target_os = "linux")]
fn main() {
    use io_amortization::reactor::*;
    use io_amortization::syscalls::*;
    use io_amortization::{copy, ns_per, uring};
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::Instant;

    fn heading(s: &str) {
        println!("\n== {s} ==");
    }
    let dir = std::env::temp_dir().join(format!("cb-io-main-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    heading("1. The toll of a system call");
    let floor = syscall_floor();
    println!("getppid(): {floor:.0} ns per call");
    println!("Instant::now() (no system call, read from the vDSO): {:.1} ns", ns_per(1000.0, || { for _ in 0..1000 { std::hint::black_box(Instant::now()); } }));

    heading("2. Writing 1,000,000 records of 16 bytes (a file, then /dev/null)");
    println!("{:<34} {:>12} {:>13} {:>14}", "way", "syscalls", "file ns/rec", "/dev/null ns/rec");
    let n = 1_000_000u64;
    let path = dir.join("records");
    for (name, way) in [
        ("one write per record", WriteWay::PerRecord),
        ("BufWriter 8 KiB", WriteWay::Buffered8K),
        ("BufWriter 64 KiB", WriteWay::Buffered64K),
        ("write_vectored, 64 records a call", WriteWay::Vectored64),
        ("one write of everything", WriteWay::OneBigWrite),
    ] {
        let mut best = f64::MAX;
        let mut calls = 0;
        for _ in 0..3 {
            let t0 = Instant::now();
            calls = write_records(&path, n, way).unwrap();
            best = best.min(t0.elapsed().as_nanos() as f64 / n as f64);
        }
        assert!(file_is_right(&path, n).unwrap());
        let mut null = f64::MAX;
        for _ in 0..3 {
            let t0 = Instant::now();
            write_records(std::path::Path::new("/dev/null"), n, way).ok();
            null = null.min(t0.elapsed().as_nanos() as f64 / n as f64);
        }
        println!("{name:<34} {calls:>12} {best:>13.1} {null:>14.1}");
    }

    heading("3. Reading the same file back");
    println!("{:<28} {:>10} {:>12}", "way", "syscalls", "ns per rec");
    let mut hashes = Vec::new();
    for (name, way) in [("read_exact per record", ReadWay::PerRecord), ("BufReader 64 KiB", ReadWay::Buffered64K), ("read_to_end", ReadWay::WholeFile)] {
        let mut best = f64::MAX;
        let (mut h, mut calls) = (0, 0);
        for _ in 0..3 {
            let t0 = Instant::now();
            (h, calls) = read_records(&path, way).unwrap();
            best = best.min(t0.elapsed().as_nanos() as f64 / n as f64);
        }
        hashes.push(h);
        println!("{name:<28} {calls:>10} {best:>12.1}");
    }
    assert!(hashes.windows(2).all(|w| w[0] == w[1]));

    heading("4. Copying a 256 MiB file (in the page cache)");
    let (src, dst) = (dir.join("src"), dir.join("dst"));
    let len = 256usize << 20;
    copy::make_source(&src, len).unwrap();
    let want = copy::hash_file(&src).unwrap();
    println!("{:<30} {:>10} {:>10} {:>10}", "way", "syscalls", "ms", "GB/s");
    let row = |name: &str, f: &dyn Fn() -> u64| {
        let mut best = f64::MAX;
        let mut calls = 0;
        for _ in 0..3 {
            let t0 = Instant::now();
            calls = f();
            best = best.min(t0.elapsed().as_secs_f64());
        }
        assert_eq!(copy::hash_file(&dst).unwrap(), want, "{name}");
        println!("{name:<30} {calls:>10} {:>10.1} {:>10.2}", best * 1e3, len as f64 / best / 1e9);
    };
    for buf in [4096usize, 64 << 10, 1 << 20] {
        row(&format!("read+write, {} KiB buffer", buf / 1024), &|| copy::copy_loop(&src, &dst, buf).unwrap());
    }
    row("sendfile, 1 GiB asked", &|| copy::copy_sendfile(&src, &dst, 1 << 30).unwrap());
    row("std::io::copy (copy_file_range)", &|| { copy::copy_std(&src, &dst).unwrap(); 0 });

    heading("5. Echo server: epoll on one thread, against a thread per connection (64-byte messages, loopback)");
    println!("{:>6} {:>18} {:>18} {:>22}", "conns", "epoll ns/msg", "threads ns/msg", "epoll events per wait");
    for conns in [1usize, 16, 128, 1024] {
        let rounds = (40_000 / conns).max(20);
        let e = EpollServer::start();
        let re = drive(e.addr, conns, rounds);
        let (w, ev) = (e.counters.waits.load(Relaxed), e.counters.events.load(Relaxed));
        drop(e);
        let t = ThreadServer::start();
        let rt = drive(t.addr, conns, rounds);
        drop(t);
        println!("{conns:>6} {:>18.0} {:>18.0} {:>22.1}", re.ns_per_msg, rt.ns_per_msg, ev as f64 / w as f64);
    }

    heading("6. io_uring: 4 KiB reads of a cached file (ns per read), batch size = reads per io_uring_enter");
    match uring::Ring::new(256) {
        Err(e) => println!("io_uring unavailable: {e}"),
        Ok(mut ring) => {
            let f = std::fs::File::open(&src).unwrap();
            let flen = len as u64;
            let count = 200_000u64;
            let want = uring::pread_blocks(&f, flen, 4096, count);
            let pread = (0..3).map(|_| { let t0 = Instant::now(); uring::pread_blocks(&f, flen, 4096, count); t0.elapsed().as_nanos() as f64 / count as f64 }).fold(f64::MAX, f64::min);
            println!("{:<22} {:>12} {:>10}", "way", "enter calls", "ns/read");
            println!("{:<22} {:>12} {:>10.0}", "pread, one per read", count, pread);
            for batch in [1u32, 8, 64, 256] {
                let mut best = f64::MAX;
                let mut enters = 0;
                for _ in 0..3 {
                    let t0 = Instant::now();
                    let (sum, e) = uring::read_blocks(&mut ring, &f, flen, 4096, count, batch).unwrap();
                    assert_eq!(sum, want);
                    enters = e;
                    best = best.min(t0.elapsed().as_nanos() as f64 / count as f64);
                }
                println!("{:<22} {:>12} {:>10.0}", format!("io_uring, batch {batch}"), enters, best);
            }
            println!("no-op requests (the toll without any work), ns each:");
            for batch in [1u32, 8, 64, 256] {
                let t0 = Instant::now();
                let total = 400_000u64;
                let (done, enters) = uring::run_nops(&mut ring, total, batch).unwrap();
                assert_eq!(done, total);
                println!("  batch {batch:>3}: {:>6.1} ns each, {enters} enter calls", t0.elapsed().as_nanos() as f64 / total as f64);
            }
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}
