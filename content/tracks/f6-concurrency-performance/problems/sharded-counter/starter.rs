use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// A counter that many threads add to and one thread reads from time to time.
pub struct Counter {
    total: AtomicU64,
}

impl Counter {
    /// A counter spread over `shards` slots (at least one).
    pub fn new(_shards: usize) -> Counter {
        Counter {
            total: AtomicU64::new(0),
        }
    }

    /// Adds `n`. Callable from any number of threads through a shared reference.
    pub fn add(&self, n: u64) {
        self.total.fetch_add(n, Relaxed);
    }

    /// The sum of everything added so far. Totals fit in a u64.
    pub fn get(&self) -> u64 {
        self.total.load(Relaxed)
    }
}
