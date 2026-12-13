//! A buffer pool with pin counts, per-frame latches and CLOCK replacement.
//!
//! Two different protections, as in every real engine. A PIN keeps a frame from being evicted or reused; it is cheap and
//! many threads can hold one. A LATCH protects the page's bytes while a thread reads or changes them; it is a reader/writer
//! lock. `read(id)` and `write(id)` do both and return a guard whose `Drop` releases the latch and then the pin, so a leaked
//! pin (a pool that slowly becomes unevictable) cannot happen. The page table and replacer sit behind one mutex that is
//! held for the lookup and for any eviction I/O (simple and correct; a production pool shards the table and does I/O
//! outside the lock). If every frame is pinned the pool panics: crabbing pins at most height + 3 pages per thread, so size
//! the pool for the thread count.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::latch::Latch;
use crate::page;
use crate::storage::{PAGE_SIZE, PageBuf, Storage};

struct Frame {
    latch: Latch,
    data: UnsafeCell<PageBuf>,
    dirty: AtomicBool,
}

// SAFETY: `data` is only touched (a) by a guard that holds `latch` (shared for reads, exclusive for writes), or (b) by the
// pool while it holds `state` and the frame has pin count 0, so no guard exists for it.
unsafe impl Sync for Frame {}

struct State {
    table: HashMap<u64, usize>,
    page_of: Vec<Option<u64>>,
    pins: Vec<u32>,
    referenced: Vec<bool>,
    hand: usize,
    free: Vec<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoolStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub write_backs: u64,
}

pub struct BufferPool {
    frames: Vec<Frame>,
    state: Mutex<State>,
    storage: Arc<dyn Storage>,
    durable_lsn: Arc<AtomicU64>,
    hits: AtomicU64,
    misses: AtomicU64,
    evictions: AtomicU64,
    write_backs: AtomicU64,
}

impl BufferPool {
    pub fn new(storage: Arc<dyn Storage>, frames: usize, durable_lsn: Arc<AtomicU64>) -> Self {
        assert!(frames >= 4);
        BufferPool {
            frames: (0..frames)
                .map(|_| Frame { latch: Latch::default(), data: UnsafeCell::new([0; PAGE_SIZE]), dirty: AtomicBool::new(false) })
                .collect(),
            state: Mutex::new(State {
                table: HashMap::new(),
                page_of: vec![None; frames],
                pins: vec![0; frames],
                referenced: vec![false; frames],
                hand: 0,
                free: (0..frames).rev().collect(),
            }),
            storage,
            durable_lsn,
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            evictions: AtomicU64::new(0),
            write_backs: AtomicU64::new(0),
        }
    }

    /// The "pool exhausted" panic fires while the mutex is held, before any state changed, so a poisoned lock is still consistent
    /// and guards dropped during that unwind must be able to unpin.
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stats(&self) -> PoolStats {
        PoolStats {
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            evictions: self.evictions.load(Ordering::Relaxed),
            write_backs: self.write_backs.load(Ordering::Relaxed),
        }
    }

    /// Pages currently pinned (should be 0 whenever no operation is running).
    pub fn pinned(&self) -> usize {
        self.lock().pins.iter().filter(|&&p| p > 0).count()
    }

    fn write_back(&self, frame: usize, id: u64) {
        // SAFETY: caller holds `state` and the frame is unpinned, so no guard can touch it.
        let data = unsafe { &*self.frames[frame].data.get() };
        let lsn = page::lsn(data);
        assert!(
            lsn <= self.durable_lsn.load(Ordering::SeqCst),
            "WAL rule broken: page {id} has LSN {lsn} but the log is only durable to {}",
            self.durable_lsn.load(Ordering::SeqCst)
        );
        let mut sealed = *data;
        page::seal(&mut sealed);
        self.storage.write_page(id, &sealed);
        self.frames[frame].dirty.store(false, Ordering::Relaxed);
        self.write_backs.fetch_add(1, Ordering::Relaxed);
    }

    /// Pin `id`, loading it (and evicting a victim) if needed. Returns the frame index.
    fn pin(&self, id: u64) -> usize {
        let mut st = self.lock();
        if let Some(&f) = st.table.get(&id) {
            st.pins[f] += 1;
            st.referenced[f] = true;
            self.hits.fetch_add(1, Ordering::Relaxed);
            return f;
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        let f = match st.free.pop() {
            Some(f) => f,
            None => {
                let n = self.frames.len();
                let mut victim = None;
                for _ in 0..2 * n {
                    let i = st.hand;
                    st.hand = (st.hand + 1) % n;
                    if st.pins[i] > 0 {
                        continue;
                    }
                    if st.referenced[i] {
                        st.referenced[i] = false; // second chance
                        continue;
                    }
                    victim = Some(i);
                    break;
                }
                let v = victim.expect("buffer pool exhausted: every frame is pinned (pool too small for the thread count)");
                let old = st.page_of[v].take().expect("an unpinned used frame holds a page");
                if self.frames[v].dirty.load(Ordering::Relaxed) {
                    self.write_back(v, old);
                }
                st.table.remove(&old);
                self.evictions.fetch_add(1, Ordering::Relaxed);
                v
            }
        };
        // SAFETY: frame `f` is free or just evicted (pin count 0) and we hold `state`.
        self.storage.read_page(id, unsafe { &mut *self.frames[f].data.get() });
        // `BTree::try_open` verified every page, so this only fires if a page is damaged while the tree is open
        assert!(page::page_ok(unsafe { &*self.frames[f].data.get() }), "page {id} fails its checksum");
        self.frames[f].dirty.store(false, Ordering::Relaxed);
        st.page_of[f] = Some(id);
        st.table.insert(id, f);
        st.pins[f] = 1;
        st.referenced[f] = true;
        f
    }

    fn unpin(&self, f: usize) {
        let mut st = self.lock();
        st.pins[f] -= 1;
    }

    pub fn read(&self, id: u64) -> ReadGuard<'_> {
        let f = self.pin(id);
        self.frames[f].latch.read();
        ReadGuard { pool: self, f, id }
    }

    /// Like `read` but gives up instead of waiting for the latch.
    pub fn try_read(&self, id: u64) -> Option<ReadGuard<'_>> {
        let f = self.pin(id);
        if self.frames[f].latch.try_read() {
            Some(ReadGuard { pool: self, f, id })
        } else {
            self.unpin(f);
            None
        }
    }

    pub fn write(&self, id: u64) -> WriteGuard<'_> {
        let f = self.pin(id);
        self.frames[f].latch.write();
        WriteGuard { pool: self, f, id, touched: false }
    }

    /// Write every dirty resident page and sync. Call only when no operation is running (the tree's gate guarantees it).
    pub fn flush_all(&self) {
        let st = self.lock();
        for (f, page) in st.page_of.iter().enumerate() {
            if let Some(id) = *page {
                assert_eq!(st.pins[f], 0, "flush_all with a pinned page");
                if self.frames[f].dirty.load(Ordering::Relaxed) {
                    self.write_back(f, id);
                }
            }
        }
        self.storage.sync_pages();
    }
}

pub struct ReadGuard<'a> {
    pool: &'a BufferPool,
    f: usize,
    pub id: u64,
}

impl Deref for ReadGuard<'_> {
    type Target = PageBuf;
    fn deref(&self) -> &PageBuf {
        // SAFETY: we hold the frame's latch shared.
        unsafe { &*self.pool.frames[self.f].data.get() }
    }
}

impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        self.pool.frames[self.f].latch.unlock_read();
        self.pool.unpin(self.f);
    }
}

pub struct WriteGuard<'a> {
    pool: &'a BufferPool,
    f: usize,
    pub id: u64,
    /// Set by the first `deref_mut`: the page must go in this operation's log record.
    pub touched: bool,
}

impl Deref for WriteGuard<'_> {
    type Target = PageBuf;
    fn deref(&self) -> &PageBuf {
        // SAFETY: we hold the frame's latch exclusively.
        unsafe { &*self.pool.frames[self.f].data.get() }
    }
}

impl DerefMut for WriteGuard<'_> {
    fn deref_mut(&mut self) -> &mut PageBuf {
        self.touched = true;
        self.pool.frames[self.f].dirty.store(true, Ordering::Relaxed);
        // SAFETY: we hold the frame's latch exclusively.
        unsafe { &mut *self.pool.frames[self.f].data.get() }
    }
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        self.pool.frames[self.f].latch.unlock_write();
        self.pool.unpin(self.f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemStorage;

    fn pool(frames: usize, pages: u64) -> (Arc<MemStorage>, BufferPool) {
        let st = Arc::new(MemStorage::new());
        for _ in 0..pages {
            st.allocate();
        }
        let p = BufferPool::new(st.clone(), frames, Arc::new(AtomicU64::new(u64::MAX)));
        (st, p)
    }

    #[test]
    fn dirty_pages_are_written_back_on_eviction_and_hits_are_counted() {
        let (st, p) = pool(4, 10);
        p.write(1)[40] = 7;
        assert_eq!(st.page_writes(), 0, "write-back, not write-through");
        for id in 2..10 {
            let _ = p.read(id);
        }
        assert_eq!(st.page_writes(), 1);
        assert_eq!(p.read(1)[40], 7, "re-read from disk after eviction");
        let before = p.stats();
        let _ = p.read(1);
        assert_eq!(p.stats().hits, before.hits + 1);
        assert_eq!(p.pinned(), 0);
    }

    #[test]
    fn a_pinned_page_is_never_the_victim() {
        let (_st, p) = pool(4, 10);
        let keep = p.read(1);
        for id in 2..10 {
            let _ = p.read(id);
        }
        assert_eq!(keep.id, 1);
        assert_eq!(p.pinned(), 1);
        drop(keep);
        assert_eq!(p.pinned(), 0);
    }

    #[test]
    #[should_panic(expected = "buffer pool exhausted")]
    fn all_pinned_panics() {
        let (_st, p) = pool(4, 10);
        let _g: Vec<_> = (1..6).map(|i| p.read(i)).collect();
    }

    #[test]
    fn try_read_fails_under_a_writer_and_does_not_leak_a_pin() {
        let (_st, p) = pool(4, 4);
        let w = p.write(1);
        assert!(p.try_read(1).is_none());
        drop(w);
        assert_eq!(p.pinned(), 0);
        assert!(p.try_read(1).is_some());
    }
}
