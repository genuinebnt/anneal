use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// One slot of the counter. `align(64)` gives each slot a cache line of its own, so one thread's adds do not invalidate
/// the line another thread is adding to.
#[repr(align(64))]
struct Shard(AtomicU64);

static NEXT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    // Threads take shard numbers in turn, the first time they add. With at least as many shards as threads, no two share one.
    static MY_SHARD: usize = NEXT.fetch_add(1, Relaxed);
}

/// A counter that many threads add to and one thread reads from time to time.
pub struct Counter {
    shards: Vec<Shard>,
}

impl Counter {
    /// A counter spread over `shards` slots (at least one).
    pub fn new(shards: usize) -> Counter {
        Counter {
            shards: (0..shards.max(1))
                .map(|_| Shard(AtomicU64::new(0)))
                .collect(),
        }
    }

    /// Adds `n`. Callable from any number of threads through a shared reference.
    pub fn add(&self, n: u64) {
        let i = MY_SHARD.with(|s| *s) % self.shards.len();
        self.shards[i].0.fetch_add(n, Relaxed);
    }

    /// The sum of everything added so far. Totals fit in a u64.
    pub fn get(&self) -> u64 {
        self.shards.iter().map(|s| s.0.load(Relaxed)).sum()
    }
}
