use std::cell::UnsafeCell;
use std::sync::atomic::{
    fence, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

/// A value that one thread updates and many threads read, as a whole, never half-written.
pub struct SeqLock<T: Copy> {
    /// Even: stable. Odd: a write is in progress. Goes up by two per write.
    seq: AtomicUsize,
    data: UnsafeCell<T>,
}

// SAFETY: readers copy the data with a volatile read and use the copy only if the sequence number did not move, so a copy
// taken during a write is thrown away. Writes are one at a time by contract.
unsafe impl<T: Copy + Send> Sync for SeqLock<T> {}

impl<T: Copy> SeqLock<T> {
    pub fn new(value: T) -> SeqLock<T> {
        SeqLock {
            seq: AtomicUsize::new(0),
            data: UnsafeCell::new(value),
        }
    }

    /// Replaces the value. At most one thread calls `write` at a time.
    pub fn write(&self, value: T) {
        let seq = &self.seq;
        let s = seq.load(Relaxed);
        seq.store(s + 1, Relaxed);
        fence(Release);
        // SAFETY: one writer at a time, so nobody else writes; readers may read concurrently and will discard what they see.
        unsafe { self.data.get().write_volatile(value) };
        seq.store(s + 2, Release);
    }

    /// A copy of the value as of some complete `write`. Never blocks a writer for long, never returns a mix of two writes.
    pub fn read(&self) -> T {
        loop {
            let s1 = self.seq.load(Acquire);
            if s1 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            // SAFETY: the copy may be torn by a concurrent write; it is returned only if the sequence number shows none.
            let v = unsafe { self.data.get().read_volatile() };
            fence(Acquire);
            let s2 = self.seq.load(Relaxed);
            if s1 == s2 {
                return v;
            }
        }
    }
}
