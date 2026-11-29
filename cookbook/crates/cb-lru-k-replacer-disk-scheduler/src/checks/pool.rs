//! The scheduler (ordering, read-your-writes, coalescing, shutdown), the pool's semantics, and a concurrency test:
//! eight threads on a 12-frame pool over 64 pages, where a torn page or a frame recycled while pinned is visible.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::checks::Rng;
use crate::pool::BufferPool;
use crate::scheduler::{Disk, DiskScheduler};
use crate::{WORDS, check_page, make_page, set_word, word};

/// The scheduler: the last of three queued writes lands, a read sees it, and dropping it drains the queue.
pub fn check_scheduler() {
    let disk = Disk::with_pages(8);
    let sched = DiskScheduler::new(disk.clone());
    // Submit without waiting so the worker sees batches: 3 writes to page 2 (only the last must land), then a read of it.
    let futs: Vec<_> = (1..=3)
        .map(|v| sched.schedule_write(2, make_page(2, v)))
        .collect();
    let rd = sched.schedule_read(2);
    let other = sched.schedule_write(5, make_page(5, 9));
    futs.iter().for_each(|f| f.recv().unwrap());
    other.recv().unwrap();
    assert_eq!(
        check_page(&rd.recv().unwrap(), 2),
        3,
        "the read queued after three writes sees the last one"
    );
    assert_eq!(check_page(&disk.read(2), 2), 3);
    // Many fire-and-forget writes, then drop: shutdown must drain the queue.
    for i in 0..200u64 {
        let _ = sched.schedule_write(8 + i % 4, make_page(8 + i % 4, i + 1));
    }
    let (reqs, batches, co) = (
        sched.stats.requests.load(Ordering::Relaxed),
        sched.stats.batches.load(Ordering::Relaxed),
        sched.stats.coalesced.load(Ordering::Relaxed),
    );
    drop(sched);
    for p in 8..12u64 {
        let last = (0..200u64).filter(|i| 8 + i % 4 == p).max().unwrap() + 1;
        assert_eq!(
            check_page(&disk.read(p), p),
            last,
            "graceful shutdown lost a queued write"
        );
    }
    println!(
        "scheduler: ordering, read-your-writes and shutdown drain OK ({reqs} reqs in {batches} batches, {co} writes coalesced)"
    );
}

/// The pool: pin exhaustion, no delete of a pinned page, lazy write-back of a dirty victim, new and deleted pages.
pub fn check_pool_semantics() {
    let disk = Disk::with_pages(10);
    let pool = BufferPool::new(3, 2, disk.clone(), 10);
    let (a, b, c) = (
        pool.fetch_read(0).unwrap(),
        pool.fetch_read(1).unwrap(),
        pool.fetch_read(2).unwrap(),
    );
    assert!(pool.fetch_read(3).is_none(), "all frames pinned: no victim");
    assert!(!pool.delete_page(1), "cannot delete a pinned page");
    drop(b);
    {
        let mut w = pool.fetch_write(3).expect("freed pin -> evictable frame");
        let v = check_page(&w, 3);
        *w = make_page(3, v + 41);
    }
    assert_eq!(
        check_page(&disk.read(3), 3),
        0,
        "write-back is lazy: not on disk yet"
    );
    drop((a, c));
    // Touch other pages until page 3's frame is the victim; its dirty data must reach the disk.
    for p in [4, 5, 6, 7] {
        drop(pool.fetch_read(p).unwrap());
    }
    assert_eq!(
        check_page(&disk.read(3), 3),
        41,
        "dirty victim written back on eviction"
    );
    let (np, mut g) = pool.new_page().unwrap();
    assert_eq!(np, 10);
    set_word(&mut g, 0, np);
    (1..WORDS).for_each(|i| set_word(&mut g, i, 5));
    drop(g);
    assert!(
        pool.delete_page(np) && pool.fetch_read(np).map(|g| word(&g, 0)) != Some(np),
        "deleted page is gone and was not written back"
    );
    pool.flush_all();
    assert_eq!(pool.dirty_count(), 0);
    pool.check();
    println!(
        "pool semantics: pin exhaustion, delete of pinned, lazy dirty write-back, new/delete page OK"
    );
}

// ======================= concurrency test =======================
/// Eight threads x 4000 random reads and writes on 12 frames over 64 pages; every write must reach the disk. Returns
/// the hit ratio, the writes and the write-backs; the counts depend on the thread schedule, the checks do not.
pub fn check_concurrency() -> (f64, u64, u64) {
    const PAGES: u64 = 64;
    let disk = Disk::with_pages(PAGES);
    for p in 0..PAGES {
        disk.write(p, &make_page(p, 1)); // version starts at 1
    }
    let pool = Arc::new(BufferPool::new(12, 2, disk.clone(), PAGES));
    let writes: Arc<Vec<AtomicU64>> = Arc::new((0..PAGES).map(|_| AtomicU64::new(0)).collect());
    let done = Arc::new(AtomicUsize::new(0));
    let t0 = Instant::now();
    // Watchdog: a deadlock must fail the run, not hang it. Progress-based (finished operations), never wall-clock: a slow run on
    // an oversubscribed machine keeps advancing and is left alone; only 30 s with ZERO finished operations aborts.
    let progress = Arc::new(AtomicU64::new(0));
    {
        let (done, progress) = (done.clone(), progress.clone());
        thread::spawn(move || {
            let (mut last, mut stalled) = (u64::MAX, 0u32);
            while done.load(Ordering::SeqCst) < 8 {
                let now = progress.load(Ordering::Relaxed);
                stalled = if now == last { stalled + 1 } else { 0 };
                last = now;
                if stalled >= 600 {
                    eprintln!("DEADLOCK: no buffer-pool operation finished for 30 s ({now} done)");
                    std::process::exit(1);
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
    }
    let handles: Vec<_> = (0..8u64)
        .map(|t| {
            let (pool, writes, done, progress) =
                (pool.clone(), writes.clone(), done.clone(), progress.clone());
            thread::spawn(move || {
                let mut rng = Rng(0x1234_5678 + t * 7919);
                for _ in 0..4000 {
                    progress.fetch_add(1, Ordering::Relaxed);
                    // Skewed: half the accesses hit 8 hot pages.
                    let id = if rng.below(2) == 0 {
                        rng.below(8)
                    } else {
                        rng.below(PAGES as usize)
                    } as u64;
                    if rng.below(10) < 3 {
                        let mut g = loop {
                            if let Some(g) = pool.fetch_write(id) {
                                break g;
                            }
                            thread::yield_now();
                        };
                        let v = check_page(&g, id);
                        thread::yield_now(); // widen the window in which a bad latch would tear the page
                        (1..WORDS).for_each(|i| set_word(&mut g, i, v + 1));
                        writes[id as usize].fetch_add(1, Ordering::SeqCst);
                    } else {
                        let g = loop {
                            if let Some(g) = pool.fetch_read(id) {
                                break g;
                            }
                            thread::yield_now();
                        };
                        let v1 = check_page(&g, id);
                        thread::yield_now(); // pinned: the frame must still hold this very page afterwards
                        assert_eq!(check_page(&g, id), v1, "page changed under a read latch");
                        let _ = g.frame();
                    }
                }
                done.fetch_add(1, Ordering::SeqCst);
            })
        })
        .collect();
    handles
        .into_iter()
        .for_each(|h| h.join().expect("worker panicked"));
    let secs = t0.elapsed().as_secs_f64();
    pool.flush_all();
    assert_eq!(pool.dirty_count(), 0, "flush_all must leave no dirty frame");
    pool.check();
    let mut total_writes = 0;
    for p in 0..PAGES {
        let n = writes[p as usize].load(Ordering::SeqCst);
        total_writes += n;
        assert_eq!(
            check_page(&disk.read(p), p),
            1 + n,
            "page {p}: disk version != 1 + committed writes (lost update)"
        );
    }
    let (h, m, wb) = pool.counters();
    println!(
        "concurrency: 8 threads x 4000 ops, 12 frames / 64 pages: {total_writes} writes all persisted, hits={h} misses={m} write-backs={wb}, {secs:.2}s"
    );
    (h as f64 / (h + m) as f64, total_writes, wb)
}
