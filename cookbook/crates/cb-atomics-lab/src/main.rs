//! Every table of the lab. `cargo run --release -p cb-atomics-lab` (about 1 minute).

use atomics_lab::cost::{contended, single_thread, Counter};
use atomics_lab::futex::{self, Condvar, Mutex as FutexMutex, SpinLock};
use atomics_lab::litmus::{message_passing, store_buffering, Fence};
use atomics_lab::seqlock::{stress, SeqLock};
use atomics_lab::spsc::{self, Layout};
use atomics_lab::tagged::{aba_scenario, circulate};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::Instant;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    heading("1. Litmus tests (1,000,000 rounds each; the count is rounds with the outcome)");
    let rounds = 200_000;
    let sb = |s, l, f| (0..5).map(|_| store_buffering(s, l, f, rounds)).collect::<Vec<_>>();
    println!("store buffering, both loads read 0 (per 200,000 rounds, five runs):");
    println!("  Relaxed store, Relaxed load:           {:?}", sb(Relaxed, Relaxed, Fence::None));
    println!("  Release store, Acquire load:           {:?}", sb(Release, Acquire, Fence::None));
    println!("  SeqCst store, SeqCst load:             {:?}", sb(SeqCst, SeqCst, Fence::None));
    println!("  Relaxed, then fence(SeqCst), then load: {:?}", sb(Relaxed, Relaxed, Fence::SeqCst));
    let mp = |s, l| (0..5).map(|_| message_passing(s, l, rounds)).collect::<Vec<_>>();
    println!("message passing, flag seen but data missing:");
    println!("  Relaxed flag store, Relaxed flag load: {:?}", mp(Relaxed, Relaxed));
    println!("  Release flag store, Acquire flag load: {:?}", mp(Release, Acquire));

    heading("2. One thread: ns per operation");
    for (name, ns) in single_thread() {
        println!("{name:<32} {ns:>6.2}");
    }

    heading("3. Contention: wall ns per operation per thread (1,000,000 operations each)");
    println!("{:>7} {:>12} {:>12} {:>14} {:>14}   CAS failures per op", "threads", "fetch_add", "CAS loop", "sharded+pad", "sharded adj.");
    for t in [1, 2, 4] {
        let ops = 1_000_000;
        let (a, b, c, d) = (contended(Counter::SharedFetchAdd, t, ops), contended(Counter::SharedCasLoop, t, ops), contended(Counter::ShardedPadded, t, ops), contended(Counter::ShardedAdjacent, t, ops));
        println!("{t:>7} {:>12.1} {:>12.1} {:>14.1} {:>14.1}   {:.2}", a.ns_per_op, b.ns_per_op, c.ns_per_op, d.ns_per_op, b.cas_failures as f64 / (t as u64 * ops) as f64);
    }

    heading("4. Locks: wall ns per lock-and-increment per thread (500,000 each)");
    println!("{:>7} {:>12} {:>12} {:>12}   futex syscalls (wait, wake)", "threads", "std", "futex", "spin");
    for t in [1, 2, 4] {
        let ops = 500_000u64;
        let std_ns = time_lock(t, ops, &StdMutex::new(0u64), |m| *m.lock().unwrap() += 1);
        let before = futex::syscalls();
        let fx_ns = time_lock(t, ops, &FutexMutex::new(0u64), |m| *m.lock() += 1);
        let after = futex::syscalls();
        let sp_ns = time_lock(t, ops, &SpinLock::new(0u64), |m| *m.lock() += 1);
        println!("{t:>7} {std_ns:>12.1} {fx_ns:>12.1} {sp_ns:>12.1}   ({}, {})", after.0 - before.0, after.1 - before.1);
    }
    let (m, cv) = (Arc::new(FutexMutex::new(0u64)), Arc::new(Condvar::new()));
    let (m2, cv2) = (m.clone(), cv.clone());
    let t0 = Instant::now();
    let h = std::thread::spawn(move || {
        for i in 1..=20_000u64 {
            let mut g = m2.lock();
            while *g != 2 * i - 1 { g = cv2.wait(g); }
            *g += 1;
            drop(g);
            cv2.notify_one();
        }
    });
    for i in 1..=20_000u64 {
        let mut g = m.lock();
        while *g != 2 * (i - 1) { g = cv.wait(g); }
        *g += 1;
        drop(g);
        cv.notify_one();
    }
    h.join().unwrap();
    println!("condvar ping-pong, 40,000 hand-offs: {:.0} ns each", t0.elapsed().as_nanos() as f64 / 40_000.0);

    heading("5. ABA");
    for tagged in [false, true] {
        let (committed, contents) = aba_scenario(tagged);
        println!("{} head: stale pop {}; stack afterwards {:?}", if tagged { "tagged  " } else { "untagged" }, if committed { "SUCCEEDED" } else { "failed   " }, contents);
    }
    for tagged in [false, true] {
        let mut bad = 0;
        for _ in 0..10 {
            let (x, y) = circulate(tagged, 64, 4, 200_000);
            let mut all: Vec<u32> = x.iter().chain(y.iter()).copied().collect();
            all.sort_unstable();
            if all != (0..64).collect::<Vec<_>>() { bad += 1; }
        }
        println!("{} stack, 4 threads moving 64 nodes: {bad} of 10 runs lost or duplicated a node", if tagged { "tagged  " } else { "untagged" });
    }

    heading("6. Seqlock");
    let (reads, torn, retries) = stress::<8>(3, 500, true);
    println!("checked read, 8 words, 3 readers, 500 ms: {reads} reads, {torn} torn, {retries} retries");
    let (reads, torn, _) = stress::<8>(3, 500, false);
    println!("unchecked read:                           {reads} reads, {torn} torn");
    println!("reader ns per read, one writer running (3 readers):");
    for (name, ns) in reader_costs() {
        println!("  {name:<10} {ns:>7.1}");
    }

    heading("7. SPSC ring, ns per item through a 1,024-slot ring (5,000,000 items)");
    for layout in [Layout::Adjacent, Layout::Padded, Layout::Cached] {
        let runs: Vec<String> = (0..3).map(|_| format!("{:.1}", spsc::run(layout, 5_000_000))).collect();
        println!("{layout:?}: {}", runs.join(", "));
    }
}

/// Wall ns per operation per thread when `threads` threads each call `f` `ops` times on one shared lock.
fn time_lock<L: Sync>(threads: usize, ops: u64, lock: &L, f: impl Fn(&L) + Sync) -> f64 {
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| (0..ops).for_each(|_| f(lock)));
        }
    });
    t0.elapsed().as_nanos() as f64 / ops as f64
}

/// Reads per second turned into ns per read: three readers and one writer run for 300 ms on each kind of lock.
fn reader_costs() -> Vec<(&'static str, f64)> {
    fn run<L: Sync>(lock: &L, read: impl Fn(&L) -> u64 + Sync, write: impl Fn(&L, u64) + Sync) -> f64 {
        let stop = AtomicBool::new(false);
        let reads = AtomicU64::new(0);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut i = 0;
                while !stop.load(Relaxed) {
                    i += 1;
                    write(lock, i);
                    std::thread::sleep(std::time::Duration::from_micros(20));
                }
            });
            for _ in 0..3 {
                s.spawn(|| {
                    let mut n = 0u64;
                    while !stop.load(Relaxed) {
                        std::hint::black_box(read(lock));
                        n += 1;
                    }
                    reads.fetch_add(n, Relaxed);
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            stop.store(true, Relaxed);
        });
        3.0 * 300e6 / reads.load(Relaxed) as f64
    }
    vec![
        ("seqlock", run(&SeqLock::new([0u64; 4]), |l| l.read()[0], |l, i| l.write([i; 4]))),
        ("RwLock", run(&RwLock::new([0u64; 4]), |l| l.read().unwrap()[0], |l, i| *l.write().unwrap() = [i; 4])),
        ("Mutex", run(&StdMutex::new([0u64; 4]), |l| l.lock().unwrap()[0], |l, i| *l.lock().unwrap() = [i; 4])),
    ]
}
