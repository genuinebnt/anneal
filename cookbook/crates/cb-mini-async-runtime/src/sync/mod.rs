//! The sync primitives, in the shape of `tokio::sync`: a oneshot channel, a bounded mpsc channel, a semaphore and
//! `Notify`. Each keeps its waiters' wakers in its own state and wakes them only after its lock is released.

pub(crate) mod mpsc; // bounded, with backpressure through wakers
pub(crate) mod oneshot; // one value, one waiter
pub(crate) mod semaphore; // permits, and Notify
