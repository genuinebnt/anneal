use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

struct State<T> {
    items: VecDeque<T>,
    closed: bool,
}

/// A bounded queue between producer and consumer threads.
pub struct Queue<T> {
    cap: usize,
    state: Mutex<State<T>>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl<T> Queue<T> {
    pub fn new(cap: usize) -> Queue<T> {
        Queue {
            cap: cap.max(1),
            state: Mutex::new(State {
                items: VecDeque::new(),
                closed: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        }
    }

    /// Waits for room, then adds `x`. Returns `Err(x)` if the queue is closed (before or while waiting).
    pub fn push(&self, x: T) -> Result<(), T> {
        let mut st = self.state.lock().unwrap();
        while st.items.len() == self.cap && !st.closed {
            st = self.not_full.wait(st).unwrap();
        }
        if st.closed {
            return Err(x);
        }
        st.items.push_back(x);
        self.not_empty.notify_one();
        Ok(())
    }

    /// Waits for an item. Returns `None` once the queue is closed and empty.
    pub fn pop(&self) -> Option<T> {
        let mut st = self.state.lock().unwrap();
        while st.items.is_empty() && !st.closed {
            st = self.not_empty.wait(st).unwrap();
        }
        let x = st.items.pop_front();
        self.not_full.notify_one();
        x
    }

    /// No more pushes succeed. Items already in the queue can still be popped.
    pub fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }
}
