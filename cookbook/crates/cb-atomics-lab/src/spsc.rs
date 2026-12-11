//! A single-producer single-consumer ring buffer in three layouts.
//!
//! The producer owns `tail` and the consumer owns `head`. The producer must read `head` to know the ring is not full, and the
//! consumer must read `tail` to know it is not empty. Each of those reads pulls in a cache line the other core keeps
//! writing, so the layout decides the speed:
//!
//! * **Adjacent**: `head` and `tail` share a cache line, so every push and pop invalidates the other side (false sharing).
//! * **Padded**: each index has a line of its own. Each side still reads the other's index on every operation.
//! * **Cached**: padded, and each side also keeps a private copy of the other's index, refreshed only when the ring looks
//!   full or empty. In steady state a side touches the other's line once per ring's worth of items, not once per item.
//!
//! Memory ordering is the minimum that works: the producer publishes with `Release` on `tail` and the consumer observes with
//! `Acquire`, and the same in the other direction for `head`, so the item written before a publish is visible after it.

use std::cell::{Cell, UnsafeCell};
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Adjacent,
    Padded,
    Cached,
}

struct Ring {
    // Indices live in one array: slot 0 is head, slot `tail_at` is tail. Eight words apart is one 64-byte line.
    idx: [AtomicUsize; 40],
    tail_at: usize,
    slots: Box<[UnsafeCell<MaybeUninit<u64>>]>,
    mask: usize,
    layout: Layout,
}

// SAFETY: a slot is written by the producer before it publishes the tail past it and read by the consumer only after it
// observes that tail; the consumer frees the slot by publishing the head and the producer rewrites it only after observing
// that head. So no slot is accessed by both sides at once.
unsafe impl Sync for Ring {}

pub struct Producer {
    ring: Arc<Ring>,
    cached_head: Cell<usize>,
}

pub struct Consumer {
    ring: Arc<Ring>,
    cached_tail: Cell<usize>,
}

// SAFETY: each end is used by one thread; the Cells are private to that end.
unsafe impl Send for Producer {}
unsafe impl Send for Consumer {}

/// A ring with room for `capacity` items (a power of two).
pub fn channel(capacity: usize, layout: Layout) -> (Producer, Consumer) {
    assert!(capacity.is_power_of_two());
    let ring = Arc::new(Ring {
        idx: std::array::from_fn(|_| AtomicUsize::new(0)),
        tail_at: if layout == Layout::Adjacent { 1 } else { 16 },
        slots: (0..capacity).map(|_| UnsafeCell::new(MaybeUninit::uninit())).collect(),
        mask: capacity - 1,
        layout,
    });
    (Producer { ring: ring.clone(), cached_head: Cell::new(0) }, Consumer { ring, cached_tail: Cell::new(0) })
}

impl Producer {
    /// Returns the item back if the ring is full.
    pub fn push(&self, v: u64) -> Result<(), u64> {
        let r = &*self.ring;
        let tail = r.idx[r.tail_at].load(Ordering::Relaxed);
        let cap = r.mask + 1;
        if r.layout == Layout::Cached {
            if tail - self.cached_head.get() == cap {
                self.cached_head.set(r.idx[0].load(Ordering::Acquire));
                if tail - self.cached_head.get() == cap {
                    return Err(v);
                }
            }
        } else if tail - r.idx[0].load(Ordering::Acquire) == cap {
            return Err(v);
        }
        // SAFETY: the slot is free: the head has passed it, so the consumer is done with it, and only this thread writes.
        unsafe { (*r.slots[tail & r.mask].get()).write(v) };
        r.idx[r.tail_at].store(tail + 1, Ordering::Release);
        Ok(())
    }
}

impl Consumer {
    pub fn pop(&self) -> Option<u64> {
        let r = &*self.ring;
        let head = r.idx[0].load(Ordering::Relaxed);
        if r.layout == Layout::Cached {
            if head == self.cached_tail.get() {
                self.cached_tail.set(r.idx[r.tail_at].load(Ordering::Acquire));
                if head == self.cached_tail.get() {
                    return None;
                }
            }
        } else if head == r.idx[r.tail_at].load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: the tail has passed this slot, so the producer wrote it and will not touch it until the head moves on.
        let v = unsafe { (*r.slots[head & r.mask].get()).assume_init() };
        r.idx[0].store(head + 1, Ordering::Release);
        Some(v)
    }
}

/// Sends `n` items 0..n through the ring and checks they arrive in order. Returns nanoseconds per item.
pub fn run(layout: Layout, n: u64) -> f64 {
    let (p, c) = channel(1024, layout);
    let t0 = std::time::Instant::now();
    let consumer = std::thread::spawn(move || {
        let mut expect = 0;
        while expect < n {
            if let Some(v) = c.pop() {
                assert_eq!(v, expect, "item out of order");
                expect += 1;
            } else {
                std::hint::spin_loop();
            }
        }
        expect
    });
    for i in 0..n {
        while p.push(i).is_err() {
            std::hint::spin_loop();
        }
    }
    assert_eq!(consumer.join().unwrap(), n);
    t0.elapsed().as_nanos() as f64 / n as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_empty() {
        for layout in [Layout::Adjacent, Layout::Padded, Layout::Cached] {
            let (p, c) = channel(4, layout);
            assert_eq!(c.pop(), None);
            for i in 0..4 {
                assert_eq!(p.push(i), Ok(()));
            }
            assert_eq!(p.push(99), Err(99), "{layout:?}");
            assert_eq!(c.pop(), Some(0));
            assert_eq!(p.push(4), Ok(()));
            assert_eq!((0..4).map(|_| c.pop().unwrap()).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
            assert_eq!(c.pop(), None);
        }
    }

    #[test]
    fn order_is_kept_across_threads() {
        for layout in [Layout::Adjacent, Layout::Padded, Layout::Cached] {
            run(layout, 2_000_000);
        }
    }

    #[test]
    fn indices_pass_the_wrap_point() {
        let (p, c) = channel(2, Layout::Cached);
        for i in 0..10_000u64 {
            p.push(i).unwrap();
            assert_eq!(c.pop(), Some(i));
        }
    }
}
