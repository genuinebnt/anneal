use std::sync::Mutex;

/// A value that one thread updates and many threads read, as a whole, never half-written.
pub struct SeqLock<T: Copy> {
    value: Mutex<T>,
}

impl<T: Copy> SeqLock<T> {
    pub fn new(value: T) -> SeqLock<T> {
        SeqLock {
            value: Mutex::new(value),
        }
    }

    /// Replaces the value. At most one thread calls `write` at a time.
    pub fn write(&self, value: T) {
        *self.value.lock().unwrap() = value;
    }

    /// A copy of the value as of some complete `write`. Never blocks a writer for long, never returns a mix of two writes.
    pub fn read(&self) -> T {
        *self.value.lock().unwrap()
    }
}
