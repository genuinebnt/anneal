use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::Arc;

/// A cache line to itself, so the producer's counter and the consumer's do not share one.
#[repr(align(64))]
struct Padded<T>(T);

struct Inner<T> {
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
    /// Items taken so far. Written only by the consumer.
    head: Padded<AtomicUsize>,
    /// Items added so far. Written only by the producer.
    tail: Padded<AtomicUsize>,
}

// SAFETY: a slot is written by the producer before it publishes `tail` with Release, and read by the consumer after it
// loads `tail` with Acquire; the producer reuses a slot only after the consumer published `head` the same way.
unsafe impl<T: Send> Sync for Inner<T> {}

impl<T> Drop for Inner<T> {
    fn drop(&mut self) {
        let (head, tail) = (*self.head.0.get_mut(), *self.tail.0.get_mut());
        let cap = self.buf.len();
        for i in head..tail {
            // SAFETY: slots head..tail hold initialised items that nobody has taken.
            unsafe { self.buf[i % cap].get_mut().assume_init_drop() };
        }
    }
}

/// The sending end. Exactly one thread owns it.
pub struct Producer<T> {
    inner: Arc<Inner<T>>,
}

/// The receiving end. Exactly one thread owns it.
pub struct Consumer<T> {
    inner: Arc<Inner<T>>,
}

/// A queue holding at most `cap` items, with one sending end and one receiving end.
pub fn channel<T: Send>(cap: usize) -> (Producer<T>, Consumer<T>) {
    assert!(cap > 0, "capacity must be at least 1");
    let buf = (0..cap)
        .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
        .collect();
    let inner = Arc::new(Inner {
        buf,
        head: Padded(AtomicUsize::new(0)),
        tail: Padded(AtomicUsize::new(0)),
    });
    (
        Producer {
            inner: inner.clone(),
        },
        Consumer { inner },
    )
}

impl<T: Send> Producer<T> {
    /// Adds `x`, or gives it back if the queue is full. Never blocks.
    pub fn push(&mut self, x: T) -> Result<(), T> {
        let inner = &*self.inner;
        let cap = inner.buf.len();
        let tail = inner.tail.0.load(Relaxed);
        let head = inner.head.0.load(Acquire);
        if tail - head == cap - 1 {
            return Err(x);
        }
        // SAFETY: the slot at `tail` is free (the consumer has moved past it) and only this thread writes slots.
        unsafe { (*inner.buf[tail % cap].get()).write(x) };
        inner.tail.0.store(tail + 1, Release);
        Ok(())
    }
}

impl<T: Send> Consumer<T> {
    /// Takes the oldest item, or `None` if the queue is empty. Never blocks.
    pub fn pop(&mut self) -> Option<T> {
        let inner = &*self.inner;
        let cap = inner.buf.len();
        let head = inner.head.0.load(Relaxed);
        let tail = inner.tail.0.load(Acquire);
        if head == tail {
            return None;
        }
        // SAFETY: the slot at `head` was written before the producer published `tail`, and only this thread takes items.
        let x = unsafe { (*inner.buf[head % cap].get()).assume_init_read() };
        inner.head.0.store(head + 1, Release);
        Some(x)
    }
}
