//! Timestamp allocators: how much does a unique, increasing number cost when many threads ask?

use crate::Padded;
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::time::Instant;

pub trait Allocator: Sync {
    /// A handle holds a thread's private state.
    type Handle: Send;
    fn handle(&self, thread: usize) -> Self::Handle;
    fn next(&self, h: &mut Self::Handle) -> u64;
}

/// One shared counter: totally ordered, and every call writes the same cache line.
pub struct Global(Padded<AtomicU64>);
impl Global {
    pub fn new() -> Self {
        Global(Padded(AtomicU64::new(1)))
    }
}
impl Allocator for Global {
    type Handle = ();
    fn handle(&self, _: usize) {}
    fn next(&self, _: &mut ()) -> u64 {
        self.0 .0.fetch_add(1, Relaxed)
    }
}

/// Each thread leases a block of `B` numbers and hands them out privately. Unique, but a later call on one thread can
/// return a smaller number than an earlier call on another.
pub struct Leased<const B: u64>(Padded<AtomicU64>);
impl<const B: u64> Leased<B> {
    pub fn new() -> Self {
        Leased(Padded(AtomicU64::new(0)))
    }
}
impl<const B: u64> Allocator for Leased<B> {
    type Handle = (u64, u64);
    fn handle(&self, _: usize) -> (u64, u64) {
        (0, 0)
    }
    fn next(&self, h: &mut (u64, u64)) -> u64 {
        if h.0 == h.1 {
            let s = self.0 .0.fetch_add(B, Relaxed);
            *h = (s, s + B);
        }
        h.0 += 1;
        h.0 - 1
    }
}

/// `N` counters on separate lines; thread t uses shard t % N and returns `count * N + shard`. Unique, unordered across shards.
pub struct Sharded<const N: usize>(Vec<Padded<AtomicU64>>);
impl<const N: usize> Sharded<N> {
    pub fn new() -> Self {
        Sharded((0..N).map(|_| Padded(AtomicU64::new(0))).collect())
    }
}
impl<const N: usize> Allocator for Sharded<N> {
    type Handle = usize;
    fn handle(&self, t: usize) -> usize {
        t % N
    }
    fn next(&self, s: &mut usize) -> u64 {
        self.0[*s].0.fetch_add(1, Relaxed) * N as u64 + *s as u64
    }
}

/// A per-thread hybrid clock: the larger of the wall clock and the last value plus one, with the thread id in the low bits.
/// No shared write at all. Ordered by time to within a clock tick, and unique across threads.
pub struct Clock {
    start: Instant,
}
impl Clock {
    pub fn new() -> Self {
        Clock { start: Instant::now() }
    }
}
impl Allocator for Clock {
    type Handle = (u64, u64); // (last, thread)
    fn handle(&self, t: usize) -> (u64, u64) {
        (0, t as u64 & 255)
    }
    fn next(&self, h: &mut (u64, u64)) -> u64 {
        let now = self.start.elapsed().as_nanos() as u64;
        h.0 = now.max(h.0 + 1);
        (h.0 << 8) | h.1
    }
}
