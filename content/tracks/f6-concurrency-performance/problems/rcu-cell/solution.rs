use std::sync::{Arc, Mutex};

/// A value that is read often and replaced rarely. Readers hold a snapshot; an update never changes a snapshot that a
/// reader already has.
pub struct Rcu<T> {
    /// The published version. Locked only long enough to clone or replace the pointer, never while user code runs.
    current: Mutex<Arc<T>>,
    /// Makes writers take turns. Readers never touch it, so a slow `f` cannot hold them up.
    writers: Mutex<()>,
}

impl<T> Rcu<T> {
    pub fn new(value: T) -> Rcu<T> {
        Rcu {
            current: Mutex::new(Arc::new(value)),
            writers: Mutex::new(()),
        }
    }

    /// The current version. Later updates do not change what this returns.
    pub fn read(&self) -> Arc<T> {
        Arc::clone(&self.current.lock().unwrap())
    }

    /// Replaces the value with `f(&current)`. Updates take turns: `f` sees the result of every update before it, and runs
    /// once. `f` may be slow, and readers must not wait for it, nor for the old version to be freed.
    pub fn update(&self, f: impl FnOnce(&T) -> T) {
        // A panic in an earlier `f` poisons this lock but leaves nothing half-written: the swap below never ran.
        let _turn = self.writers.lock().unwrap_or_else(|e| e.into_inner());
        let old = self.read();
        let next = Arc::new(f(&old));
        // The old version is dropped after the lock is released, so a slow `Drop` never holds readers up.
        let _retired = std::mem::replace(&mut *self.current.lock().unwrap(), next);
    }
}
