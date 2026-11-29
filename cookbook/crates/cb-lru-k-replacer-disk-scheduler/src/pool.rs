//! The buffer pool: frames with a `RwLock` each (the page latch) and one mutex over the metadata. Fetching a page returns
//! an RAII guard that keeps it pinned; dropping the guard releases the latch first, then the pin. A dirty victim is
//! written back through the scheduler before its frame is reused.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::replacer::LruKReplacer;
use crate::scheduler::{Disk, DiskScheduler};
use crate::{PAGE_SIZE, Page};

struct State {
    table: HashMap<u64, usize>,
    page_of: Vec<Option<u64>>,
    pins: Vec<usize>,
    dirty: Vec<bool>,
    generation: Vec<u64>,
    free: Vec<usize>,
    rep: LruKReplacer,
    next_page: u64,
    hits: u64,
    misses: u64,
    writebacks: u64,
}

/// A fixed number of frames over a disk, with an LRU-K replacer and a disk scheduler.
pub struct BufferPool {
    frames: Vec<RwLock<Page>>,
    st: Mutex<State>,
    sched: DiskScheduler,
}

/// A pinned page under a shared latch. Dropping it releases the latch, then the pin.
pub struct ReadGuard<'a> {
    pool: &'a BufferPool,
    frame: usize,
    g: Option<RwLockReadGuard<'a, Page>>,
}

/// A pinned page under an exclusive latch, already marked dirty. Dropping it releases the latch, then the pin.
pub struct WriteGuard<'a> {
    pool: &'a BufferPool,
    frame: usize,
    g: Option<RwLockWriteGuard<'a, Page>>,
}

impl Deref for ReadGuard<'_> {
    type Target = Page;
    fn deref(&self) -> &Page {
        self.g.as_ref().unwrap()
    }
}

impl Deref for WriteGuard<'_> {
    type Target = Page;
    fn deref(&self) -> &Page {
        self.g.as_ref().unwrap()
    }
}

impl DerefMut for WriteGuard<'_> {
    fn deref_mut(&mut self) -> &mut Page {
        self.g.as_mut().unwrap()
    }
}

impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        self.g.take(); // unlatch first, then unpin
        self.pool.unpin(self.frame);
    }
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        self.g.take();
        self.pool.unpin(self.frame);
    }
}

impl ReadGuard<'_> {
    pub fn frame(&self) -> usize {
        self.frame
    }
}

impl BufferPool {
    pub fn new(frames: usize, k: usize, disk: Arc<Disk>, first_new_page: u64) -> BufferPool {
        BufferPool {
            frames: (0..frames).map(|_| RwLock::new([0; PAGE_SIZE])).collect(),
            st: Mutex::new(State {
                table: HashMap::new(),
                page_of: vec![None; frames],
                pins: vec![0; frames],
                dirty: vec![false; frames],
                generation: vec![0; frames],
                free: (0..frames).rev().collect(),
                rep: LruKReplacer::new(k),
                next_page: first_new_page,
                hits: 0,
                misses: 0,
                writebacks: 0,
            }),
            sched: DiskScheduler::new(disk),
        }
    }
    fn unpin(&self, f: usize) {
        let mut s = self.st.lock().unwrap();
        assert!(s.pins[f] > 0);
        s.pins[f] -= 1;
        if s.pins[f] == 0 {
            s.rep.set_evictable(f, true);
        }
    }
    /// Find a frame for a new resident page: free list first, then the replacer; write back a dirty victim.
    fn take_frame(&self, s: &mut State) -> Option<usize> {
        let f = s.free.pop().or_else(|| s.rep.evict())?;
        if let Some(old) = s.page_of[f].take() {
            if s.dirty[f] {
                let data = *self.frames[f].read().unwrap(); // pins == 0, so no guard can hold this latch
                self.sched.schedule_write(old, data).recv().unwrap();
                s.writebacks += 1;
            }
            s.table.remove(&old);
        }
        s.dirty[f] = false;
        Some(f)
    }
    /// Pin `id` (loading it on a miss). Returns None when every frame is pinned.
    fn pin(&self, id: u64, for_write: bool) -> Option<usize> {
        let mut s = self.st.lock().unwrap();
        let f = if let Some(&f) = s.table.get(&id) {
            s.hits += 1;
            f
        } else {
            let f = self.take_frame(&mut s)?;
            s.misses += 1;
            *self.frames[f].write().unwrap() = self.sched.schedule_read(id).recv().unwrap();
            s.table.insert(id, f);
            s.page_of[f] = Some(id);
            f
        };
        s.pins[f] += 1;
        s.rep.record_access(f);
        s.rep.set_evictable(f, false);
        if for_write {
            s.dirty[f] = true;
            s.generation[f] += 1;
        }
        Some(f)
    }
    pub fn fetch_read(&self, id: u64) -> Option<ReadGuard<'_>> {
        let frame = self.pin(id, false)?;
        Some(ReadGuard {
            pool: self,
            frame,
            g: Some(self.frames[frame].read().unwrap()),
        })
    }
    pub fn fetch_write(&self, id: u64) -> Option<WriteGuard<'_>> {
        let frame = self.pin(id, true)?;
        Some(WriteGuard {
            pool: self,
            frame,
            g: Some(self.frames[frame].write().unwrap()),
        })
    }
    /// Allocate a fresh zeroed page id and return it pinned for writing.
    pub fn new_page(&self) -> Option<(u64, WriteGuard<'_>)> {
        let id = {
            let mut s = self.st.lock().unwrap();
            let f = self.take_frame(&mut s)?;
            let id = s.next_page;
            s.next_page += 1;
            *self.frames[f].write().unwrap() = [0; PAGE_SIZE];
            s.table.insert(id, f);
            s.page_of[f] = Some(id);
            s.free.push(f); // hand the frame back; `pin` below finds it as a hit
            s.table.insert(id, f);
            id
        };
        // The frame sits on the free list only for an instant while we hold no one else's pin; re-pin as a hit.
        let mut s = self.st.lock().unwrap();
        let f = s.table[&id];
        s.free.retain(|&x| x != f);
        s.pins[f] += 1;
        s.rep.record_access(f);
        s.rep.set_evictable(f, false);
        s.dirty[f] = true;
        s.generation[f] += 1;
        drop(s);
        Some((
            id,
            WriteGuard {
                pool: self,
                frame: f,
                g: Some(self.frames[f].write().unwrap()),
            },
        ))
    }
    pub fn delete_page(&self, id: u64) -> bool {
        let mut s = self.st.lock().unwrap();
        let Some(&f) = s.table.get(&id) else {
            return true;
        };
        if s.pins[f] > 0 {
            return false;
        }
        s.rep.remove(f);
        s.table.remove(&id);
        s.page_of[f] = None;
        s.dirty[f] = false; // a deleted page is not written back
        s.free.push(f);
        true
    }
    pub fn flush_page(&self, id: u64) {
        let (f, g0) = {
            let mut s = self.st.lock().unwrap();
            let Some(&f) = s.table.get(&id) else { return };
            if !s.dirty[f] {
                return;
            }
            s.pins[f] += 1; // keep it resident while we copy
            s.rep.set_evictable(f, false);
            (f, s.generation[f])
        };
        let data = *self.frames[f].read().unwrap(); // waits for any active writer
        self.sched.schedule_write(id, data).recv().unwrap();
        {
            let mut s = self.st.lock().unwrap();
            if s.generation[f] == g0 {
                s.dirty[f] = false; // nobody wrote since our snapshot
            }
            s.writebacks += 1;
        }
        self.unpin(f);
    }
    pub fn flush_all(&self) {
        let ids: Vec<u64> = self.st.lock().unwrap().table.keys().copied().collect();
        ids.into_iter().for_each(|id| self.flush_page(id));
    }
    pub fn dirty_count(&self) -> usize {
        self.st.lock().unwrap().dirty.iter().filter(|&&d| d).count()
    }
    pub fn counters(&self) -> (u64, u64, u64) {
        let s = self.st.lock().unwrap();
        (s.hits, s.misses, s.writebacks)
    }
    /// Metadata consistency (call when quiescent).
    pub(crate) fn check(&self) {
        let s = self.st.lock().unwrap();
        for (f, p) in s.page_of.iter().enumerate() {
            match p {
                Some(id) => assert_eq!(s.table.get(id), Some(&f)),
                None => assert!(s.free.contains(&f) && s.pins[f] == 0 && !s.dirty[f]),
            }
        }
        assert_eq!(s.table.len(), s.page_of.iter().flatten().count());
        let unpinned_resident = (0..s.pins.len())
            .filter(|&f| s.page_of[f].is_some() && s.pins[f] == 0)
            .count();
        assert_eq!(
            s.rep.size(),
            unpinned_resident,
            "replacer evictable set == resident unpinned frames"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check_page, make_page};

    #[test]
    fn dropping_a_guard_makes_its_frame_evictable_again() {
        let pool = BufferPool::new(1, 2, Disk::with_pages(4), 4);
        let g = pool.fetch_read(0).unwrap();
        assert!(pool.fetch_read(1).is_none(), "the only frame is pinned");
        drop(g);
        assert_eq!(check_page(&pool.fetch_read(1).unwrap(), 1), 0);
        pool.check();
    }

    #[test]
    fn two_readers_share_a_page_and_its_pin() {
        let pool = BufferPool::new(2, 2, Disk::with_pages(4), 4);
        let (a, b) = (pool.fetch_read(2).unwrap(), pool.fetch_read(2).unwrap());
        assert_eq!(a.frame(), b.frame());
        assert_eq!(pool.counters().0, 1, "the second fetch was a hit");
    }

    #[test]
    fn a_flushed_page_is_clean_and_on_disk() {
        let disk = Disk::with_pages(4);
        let pool = BufferPool::new(2, 2, disk.clone(), 4);
        *pool.fetch_write(1).unwrap() = make_page(1, 5);
        assert_eq!(pool.dirty_count(), 1);
        pool.flush_page(1);
        assert_eq!((pool.dirty_count(), check_page(&disk.read(1), 1)), (0, 5));
    }
}
