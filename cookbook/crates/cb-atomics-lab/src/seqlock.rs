//! A sequence lock: readers never block the writer and never write to shared memory.
//!
//! The writer makes a counter odd, writes the data, makes the counter even again. A reader reads the counter, reads the data,
//! reads the counter once more, and keeps the data only if the two counter reads match and are even. Otherwise a write
//! overlapped and it tries again. Readers add no cache-line traffic, so they scale with the cores, and the price is that a
//! reader can retry and that the data must be plain words that are safe to read while half written.
//!
//! The data is stored as `AtomicU64` words read and written with `Relaxed`, which makes a torn read well-defined in Rust (a
//! plain read racing a write is undefined behaviour). The ordering that matters is in the fences: `Release` between the odd
//! counter and the data, `Acquire` between the data and the second counter read.
//!
//! One writer at a time. `write` takes a small lock to enforce that.

use std::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering};

pub struct SeqLock<const N: usize> {
    seq: AtomicU64,
    words: [AtomicU64; N],
    writer: AtomicBool,
    retries: AtomicU64,
}

impl<const N: usize> SeqLock<N> {
    pub fn new(init: [u64; N]) -> Self {
        SeqLock { seq: AtomicU64::new(0), words: init.map(AtomicU64::new), writer: AtomicBool::new(false), retries: AtomicU64::new(0) }
    }

    pub fn write(&self, value: [u64; N]) {
        while self.writer.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            std::hint::spin_loop();
        }
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        for (w, v) in self.words.iter().zip(value) {
            w.store(v, Ordering::Relaxed);
        }
        self.seq.store(s + 2, Ordering::Release);
        self.writer.store(false, Ordering::Release);
    }

    pub fn read(&self) -> [u64; N] {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 == 0 {
                let mut out = [0u64; N];
                for (o, w) in out.iter_mut().zip(&self.words) {
                    *o = w.load(Ordering::Relaxed);
                }
                fence(Ordering::Acquire);
                if self.seq.load(Ordering::Relaxed) == s1 {
                    return out;
                }
            }
            self.retries.fetch_add(1, Ordering::Relaxed);
            std::hint::spin_loop();
        }
    }

    /// A read with no sequence check, for showing what the counter prevents.
    pub fn read_unchecked(&self) -> [u64; N] {
        let mut out = [0u64; N];
        for (o, w) in out.iter_mut().zip(&self.words) {
            *o = w.load(Ordering::Relaxed);
        }
        out
    }

    pub fn retries(&self) -> u64 {
        self.retries.load(Ordering::Relaxed)
    }
}

/// A writer stores `[i; N]` repeatedly while `readers` threads read for `millis`. Returns (reads, torn reads, retries), where
/// a torn read is one whose words are not all equal. `checked` chooses `read` or `read_unchecked`.
pub fn stress<const N: usize>(readers: usize, millis: u64, checked: bool) -> (u64, u64, u64) {
    let lock = SeqLock::<N>::new([0; N]);
    let stop = AtomicBool::new(false);
    let reads = AtomicU64::new(0);
    let torn = AtomicU64::new(0);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                i += 1;
                lock.write([i; N]);
            }
        });
        for _ in 0..readers {
            s.spawn(|| {
                let (mut n, mut bad) = (0u64, 0u64);
                while !stop.load(Ordering::Relaxed) {
                    let v = if checked { lock.read() } else { lock.read_unchecked() };
                    n += 1;
                    bad += v.iter().any(|&x| x != v[0]) as u64;
                }
                reads.fetch_add(n, Ordering::Relaxed);
                torn.fetch_add(bad, Ordering::Relaxed);
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(millis));
        stop.store(true, Ordering::Relaxed);
    });
    (reads.load(Ordering::Relaxed), torn.load(Ordering::Relaxed), lock.retries())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_thread_round_trip() {
        let l = SeqLock::new([1, 2, 3]);
        assert_eq!(l.read(), [1, 2, 3]);
        l.write([4, 5, 6]);
        assert_eq!(l.read(), [4, 5, 6]);
        assert_eq!(l.retries(), 0);
    }

    #[test]
    fn checked_reads_are_never_torn() {
        let (reads, torn, _) = stress::<8>(3, 400, true);
        assert!(reads > 0);
        assert_eq!(torn, 0);
    }

    #[test]
    fn two_writers_serialize() {
        let l = SeqLock::new([0u64; 4]);
        std::thread::scope(|s| {
            for t in 1..=2u64 {
                let l = &l;
                s.spawn(move || {
                    for i in 0..20_000 {
                        l.write([t * 1_000_000 + i; 4]);
                    }
                });
            }
            let l = &l;
            s.spawn(move || {
                for _ in 0..20_000 {
                    let v = l.read();
                    assert!(v.iter().all(|&x| x == v[0]));
                }
            });
        });
    }
}
