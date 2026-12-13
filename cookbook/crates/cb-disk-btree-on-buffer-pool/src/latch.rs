//! A reader/writer latch that is not tied to a Rust borrow. `std::sync::RwLock` guards borrow the lock, so a guard cannot
//! live in a `Vec` next to the frame it came from, and crabbing needs exactly that: hold a few latches, drop the oldest.
//! This one is a counter and a condition variable. Writers can starve under a steady stream of readers; a real latch
//! queues, but the tree's correctness does not depend on fairness.

use std::sync::{Condvar, Mutex};

#[derive(Default)]
pub struct Latch {
    state: Mutex<(u32, bool)>, // (readers, writer)
    cv: Condvar,
}

impl Latch {
    pub fn read(&self) {
        let mut s = self.state.lock().unwrap();
        while s.1 {
            s = self.cv.wait(s).unwrap();
        }
        s.0 += 1;
    }
    pub fn write(&self) {
        let mut s = self.state.lock().unwrap();
        while s.1 || s.0 > 0 {
            s = self.cv.wait(s).unwrap();
        }
        s.1 = true;
    }
    pub fn try_read(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.1 {
            return false;
        }
        s.0 += 1;
        true
    }
    pub fn unlock_read(&self) {
        let mut s = self.state.lock().unwrap();
        s.0 -= 1;
        if s.0 == 0 {
            self.cv.notify_all();
        }
    }
    pub fn unlock_write(&self) {
        let mut s = self.state.lock().unwrap();
        s.1 = false;
        self.cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn readers_share_writers_exclude() {
        let l = Latch::default();
        l.read();
        assert!(l.try_read());
        l.unlock_read();
        l.unlock_read();
        l.write();
        assert!(!l.try_read());
        l.unlock_write();
        assert!(l.try_read());
        l.unlock_read();
    }

    #[test]
    fn writer_waits_for_reader() {
        let l = Arc::new(Latch::default());
        l.read();
        let l2 = l.clone();
        let t = std::thread::spawn(move || {
            l2.write();
            l2.unlock_write();
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
        l.unlock_read();
        t.join().unwrap();
    }
}
