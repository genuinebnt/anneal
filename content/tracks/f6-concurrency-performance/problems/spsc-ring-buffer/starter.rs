use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The sending end. Exactly one thread owns it.
pub struct Producer<T> {
    inner: Arc<(usize, Mutex<VecDeque<T>>)>,
}

/// The receiving end. Exactly one thread owns it.
pub struct Consumer<T> {
    inner: Arc<(usize, Mutex<VecDeque<T>>)>,
}

/// A queue holding at most `cap` items, with one sending end and one receiving end.
pub fn channel<T: Send>(cap: usize) -> (Producer<T>, Consumer<T>) {
    assert!(cap > 0, "capacity must be at least 1");
    let inner = Arc::new((cap, Mutex::new(VecDeque::with_capacity(cap))));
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
        let mut q = self.inner.1.lock().unwrap();
        if q.len() == self.inner.0 {
            return Err(x);
        }
        q.push_back(x);
        Ok(())
    }
}

impl<T: Send> Consumer<T> {
    /// Takes the oldest item, or `None` if the queue is empty. Never blocks.
    pub fn pop(&mut self) -> Option<T> {
        self.inner.1.lock().unwrap().pop_front()
    }
}
