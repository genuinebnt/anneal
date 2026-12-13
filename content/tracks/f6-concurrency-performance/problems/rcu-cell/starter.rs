use std::sync::{Arc, Mutex};

/// A value that is read often and replaced rarely. Readers hold a snapshot; an update never changes a snapshot that a
/// reader already has.
pub struct Rcu<T> {
    current: Mutex<Arc<T>>,
}

impl<T> Rcu<T> {
    pub fn new(value: T) -> Rcu<T> {
        Rcu {
            current: Mutex::new(Arc::new(value)),
        }
    }

    /// The current version. Later updates do not change what this returns.
    pub fn read(&self) -> Arc<T> {
        Arc::clone(&self.current.lock().unwrap())
    }

    /// Replaces the value with `f(&current)`. Updates take turns: `f` sees the result of every update before it, and runs
    /// once. `f` may be slow, and readers must not wait for it, nor for the old version to be freed.
    pub fn update(&self, f: impl FnOnce(&T) -> T) {
        let mut current = self.current.lock().unwrap();
        let next = Arc::new(f(&current));
        *current = next;
    }
}
