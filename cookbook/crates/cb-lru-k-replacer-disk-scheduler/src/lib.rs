//! RECIPE 701 (database): LRU-K replacer, a background disk scheduler with futures, and a concurrent buffer pool with page guards.
//! LEVEL: advanced
//! Use in: database buffer managers, page caches, any cache that must survive one-off sequential scans.   Run: cargo run --release -p cb-lru-k-replacer-disk-scheduler
//! COMMON USES: the LRU-K policy of the CMU 15-445 / BusTub buffer pool project, the scan-resistant midpoint LRU lists of
//! InnoDB's buffer pool, 2Q/ARC-style caches in file systems, and the "submit IO, get a future, a worker thread does the disk
//! work" pattern used by storage engines to batch and order requests.
//! Course: CMU 15-445 Intro to Database Systems, Lecture 04 (Database Storage II / buffer pool) and the buffer-pool project.

//!
//! WHAT: three cooperating pieces.
//! 1. `LruKReplacer`: remembers the last K access timestamps of every frame. BACKWARD K-DISTANCE = now - (timestamp of the K-th
//!    most recent access). Evict the evictable frame with the LARGEST distance; a frame with fewer than K accesses has distance
//!    +infinity and loses first, ties broken by the EARLIEST FIRST ACCESS (classic LRU among the one-hit wonders). A page that a
//!    sequential scan touched once is +inf, so it is evicted before any page that was reused: scan resistance. K=1 is plain LRU.
//! 2. `DiskScheduler`: a worker thread owns the disk and consumes a channel of read/write requests. Each request carries a
//!    oneshot (an `mpsc` channel used once) that is the caller's FUTURE: `schedule_read(p).recv()` blocks until done. The worker
//!    drains everything queued into a BATCH, stable-sorts it by page id (disk-order, and per-page request order is kept so a
//!    read never overtakes an earlier write), and COALESCES back-to-back writes to one page into a single disk write. Dropping
//!    the scheduler sends a Shutdown request behind everything else, so queued work finishes before the thread is joined.
//! 3. `BufferPool`: frames with a `RwLock` each (the page LATCH), one mutex over the metadata (page table, pin counts, dirty
//!    bits, free list, replacer). `fetch_read/fetch_write/new_page` return RAII GUARDS: the page stays pinned (never evictable)
//!    while a guard lives, and dropping releases the latch BEFORE unpinning so a frame can never be recycled under a latch.
//!    A dirty victim is written back through the scheduler before its frame is reused; `flush_all` persists the rest.
//!    Writers mark the frame dirty (and bump a generation) when they acquire the latch, so a concurrent flush can only clear a
//!    dirty bit if nobody wrote after its snapshot.
//!
//! VERIFIED: the replacer against a brute-force oracle (20k random ops, K = 1, 2, 3); the scheduler's ordering, coalescing and
//! shutdown; pool semantics (pin exhaustion, delete of pinned pages, write-back on eviction); a concurrency test with 8 threads
//! doing random fetches on a 12-frame pool over 64 pages (page contents are `[page_id, v, v, v, ...]`, so a torn read or a
//! recycled-while-pinned frame is visible; after `flush_all` the disk must hold exactly the number of writes each page took);
//! and the hit ratios of LRU, CLOCK and LRU-2 on a scan-polluted trace (asserts LRU-2 >= LRU; the real pool must match the
//! standalone simulation exactly).
//!
//! Read: https://15445.courses.cs.cmu.edu/fall2024/project1/ (the buffer pool project: LRU-K, disk scheduler, page guards),
//! https://15445.courses.cs.cmu.edu/fall2024/slides/06-bufferpool.pdf (buffer pool lecture); the LRU-K paper itself is
//! O'Neil, O'Neil and Weikum, "The LRU-K page replacement algorithm for database disk buffering", SIGMOD 1993.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the three pieces in the order the header lists them: replacer (which frame to evict), scheduler (the disk and
// the worker thread that owns it) and pool (frames, latches, pins and the RAII page guards, built on the other two).
// The checks, the brute-force oracle and the hit-ratio simulation live in `checks/`.
mod pool; // the buffer pool: page table, pin counts, dirty bits, page guards
mod replacer; // LRU-K: evict the frame with the largest backward K-distance
mod scheduler; // the disk, and a worker thread that batches, orders and coalesces requests

pub mod checks;

pub use pool::{BufferPool, ReadGuard, WriteGuard};
pub use replacer::LruKReplacer;
pub use scheduler::{Disk, DiskScheduler};

/// Bytes in a page (small, so the tests can hold many).
pub const PAGE_SIZE: usize = 64;
/// `u64` words in a page.
pub const WORDS: usize = PAGE_SIZE / 8;
/// One page of bytes.
pub type Page = [u8; PAGE_SIZE];

/// Word `i` of a page.
pub fn word(p: &Page, i: usize) -> u64 {
    u64::from_le_bytes(p[i * 8..i * 8 + 8].try_into().unwrap())
}

/// Sets word `i` of a page.
pub fn set_word(p: &mut Page, i: usize, v: u64) {
    p[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
}

/// Page layout used by the tests: word 0 = page id, words 1.. all equal to a version number.
pub fn make_page(id: u64, version: u64) -> Page {
    let mut p = [0; PAGE_SIZE];
    set_word(&mut p, 0, id);
    (1..WORDS).for_each(|i| set_word(&mut p, i, version));
    p
}

/// Checks a test page: word 0 is `id`, and every other word holds the same version, which it returns. A frame that was
/// recycled while pinned, or a torn write, fails here.
pub fn check_page(p: &Page, id: u64) -> u64 {
    assert_eq!(
        word(p, 0),
        id,
        "frame holds the wrong page: recycled while pinned?"
    );
    let v = word(p, 1);
    assert!((1..WORDS).all(|i| word(p, i) == v), "torn page {id}");
    v
}
