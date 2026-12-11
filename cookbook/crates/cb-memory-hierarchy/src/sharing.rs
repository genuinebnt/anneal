//! False sharing: independent counters on one cache line.
//!
//! Each thread adds to its own counter with `fetch_add` and never reads another's. If the counters sit on the same 64-byte line, each
//! write takes the line from the other cores' caches, and the threads wait for each other although they share no data.
//! Padding each counter to its own line removes the wait. The only difference between the two runs is the address.
//!
//! The first version of this experiment used a plain load and store, written with volatile accesses, and showed no slowdown
//! at all on this virtual machine: 0.27 ns per increment with one thread or four, on one line or on four. That result was not
//! explained, so the experiment uses `fetch_add`, which is what a shared counter in real code uses, and which does show it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Barrier;
use std::time::Instant;

/// 64 counters in one 128-byte-aligned block. Thread `t` uses counter `t * stride`. With stride 1 the counters sit side by
/// side, eight to a line. With stride 16 they are 128 bytes apart, which clears the adjacent-line prefetcher as well as the
/// line. Both layouts are the same allocation and the same code, so the address is the only difference.
#[repr(align(128))]
pub struct Block(pub [AtomicU64; 64]);

pub fn block() -> &'static Block {
    Box::leak(Box::new(Block(std::array::from_fn(|_| AtomicU64::new(0)))))
}

/// Runs `threads` threads, each adding one `per_thread` times to its own counter. Returns the wall time in nanoseconds per
/// increment of one thread, and the sum of all counters.
pub fn run(threads: usize, per_thread: u64, stride: usize) -> (f64, u64) {
    assert!(threads >= 1 && (threads - 1) * stride < 64);
    let b = block();
    let barrier = Barrier::new(threads + 1);
    let start = std::thread::scope(|s| {
        for t in 0..threads {
            let barrier = &barrier;
            let counter = &b.0[t * stride];
            s.spawn(move || {
                barrier.wait();
                for _ in 0..per_thread {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        barrier.wait();
        Instant::now()
    });
    let ns = start.elapsed().as_nanos() as f64;
    (ns / per_thread as f64, b.0.iter().map(|a| a.load(Ordering::Relaxed)).sum())
}

/// Counters side by side.
pub fn ns_packed(threads: usize, per_thread: u64) -> (f64, u64) {
    run(threads, per_thread, 1)
}

/// Counters 128 bytes apart.
pub fn ns_padded(threads: usize, per_thread: u64) -> (f64, u64) {
    run(threads, per_thread, 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_increment_is_counted_in_both_layouts() {
        for threads in [1, 2, 4] {
            assert_eq!(ns_packed(threads, 10_000).1, 10_000 * threads as u64);
            assert_eq!(ns_padded(threads, 10_000).1, 10_000 * threads as u64);
        }
    }

    #[test]
    fn the_block_is_aligned_and_spaces_counters_as_designed() {
        let b = block();
        assert_eq!(b as *const Block as usize % 128, 0);
        let (c0, c1, c16) = (b.0[0].as_ptr() as usize, b.0[1].as_ptr() as usize, b.0[16].as_ptr() as usize);
        assert_eq!(c1 - c0, 8);
        assert_eq!(c16 - c0, 128);
    }
}
