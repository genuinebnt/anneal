//! The three window limiters. Each counts requests against a window of time; they differ in how exact the count
//! is and how much state a key needs.
//!
//! - [`FixedWindow`]: one counter that resets at each window edge. Cheap, but it lets 2x the limit through
//!   around an edge.
//! - [`SlidingLog`]: every admitted timestamp. Exact, but O(limit) memory per key.
//! - [`SlidingCounter`]: the last window's count, weighted by how much of it is still in view, plus the current
//!   count. O(1) and approximate.

use std::collections::VecDeque;
use std::mem::size_of;

use crate::Limiter;

// ---- 1. fixed window: a counter that resets at window edges. O(1) memory, but allows 2x at the boundary ----
pub struct FixedWindow {
    limit: u32,
    window_ms: u64,
    last_ms: u64, // latest time seen; its window is the one `count` belongs to
    count: u32,
}
impl FixedWindow {
    pub fn new(limit: u32, window_ms: u64) -> Self {
        Self {
            limit,
            window_ms,
            last_ms: 0,
            count: 0,
        }
    }
}
impl Limiter for FixedWindow {
    fn name(&self) -> &'static str {
        "fixed-window"
    }
    fn check(&mut self, now_ms: u64) -> bool {
        let now_ms = now_ms.max(self.last_ms);
        if now_ms / self.window_ms != self.last_ms / self.window_ms {
            self.count = 0;
        }
        self.last_ms = now_ms;
        let ok = self.count < self.limit;
        self.count += ok as u32;
        ok
    }
    fn recovery_ms(&self) -> u64 {
        self.window_ms
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.last_ms) + size_of_val(&self.count)
    }
}

// ---- 2. sliding window log: remember every admitted timestamp. Exact, but O(limit) memory per key ----
pub struct SlidingLog {
    limit: usize,
    window_ms: u64,
    log: VecDeque<u64>,
}
impl SlidingLog {
    pub fn new(limit: u32, window_ms: u64) -> Self {
        Self {
            limit: limit as usize,
            window_ms,
            log: VecDeque::with_capacity(limit as usize),
        }
    }
}
impl Limiter for SlidingLog {
    fn name(&self) -> &'static str {
        "sliding-log"
    }
    // No clamp needed for rollback: a stamp taken at an earlier time sits behind the newer front entry, and only the front
    // is popped, so it stays at least as long as that newer one (the self-check compares this with a clamped clock).
    fn check(&mut self, now_ms: u64) -> bool {
        // Keep only timestamps inside (now - window, now]; this matches the half-open window the harness measures.
        while self
            .log
            .front()
            .is_some_and(|&t| t + self.window_ms <= now_ms)
        {
            self.log.pop_front();
        }
        let ok = self.log.len() < self.limit;
        if ok {
            self.log.push_back(now_ms);
        }
        ok
    }
    fn recovery_ms(&self) -> u64 {
        self.window_ms
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.log) + self.log.capacity() * size_of::<u64>()
    }
}

// ---- 3. sliding window counter: estimate = prev * (fraction of prev still in view) + cur. O(1), approximate ----
pub struct SlidingCounter {
    limit: f64,
    window_ms: u64,
    last_ms: u64,
    cur: u32,
    prev: u32,
}
impl SlidingCounter {
    pub fn new(limit: u32, window_ms: u64) -> Self {
        Self {
            limit: limit as f64,
            window_ms,
            last_ms: 0,
            cur: 0,
            prev: 0,
        }
    }
    /// `now_ms` is never before `last_ms`.
    fn roll(&mut self, now_ms: u64) {
        match now_ms / self.window_ms - self.last_ms / self.window_ms {
            0 => {}
            1 => (self.prev, self.cur) = (self.cur, 0),
            _ => (self.prev, self.cur) = (0, 0), // a whole idle window passed: nothing is left to weigh
        }
        self.last_ms = now_ms;
    }
}
impl Limiter for SlidingCounter {
    fn name(&self) -> &'static str {
        "sliding-counter"
    }
    fn check(&mut self, now_ms: u64) -> bool {
        let now_ms = now_ms.max(self.last_ms);
        self.roll(now_ms);
        let elapsed = (now_ms % self.window_ms) as f64 / self.window_ms as f64;
        let estimate = self.prev as f64 * (1.0 - elapsed) + self.cur as f64;
        let ok = estimate + 1.0 <= self.limit;
        self.cur += ok as u32;
        ok
    }
    fn recovery_ms(&self) -> u64 {
        2 * self.window_ms // after only one window the old count is still weighed as `prev`
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.last_ms) + size_of_val(&self.cur) + size_of_val(&self.prev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_window_lets_twice_the_limit_through_around_an_edge() {
        let mut l = FixedWindow::new(3, 1000);
        let before = (0..5).filter(|_| l.check(999)).count();
        let after = (0..5).filter(|_| l.check(1000)).count();
        assert_eq!(
            (before, after),
            (3, 3),
            "6 requests in 1 ms: the edge resets the count"
        );
    }

    #[test]
    fn sliding_log_frees_a_slot_exactly_one_window_after_the_admit() {
        let mut l = SlidingLog::new(1, 1000);
        assert!(l.check(100));
        assert!(
            !l.check(1099),
            "the first stamp is still inside (now - window, now]"
        );
        assert!(l.check(1100), "and leaves the window exactly 1000 ms later");
    }

    #[test]
    fn sliding_counter_weighs_the_previous_window_by_what_is_still_in_view() {
        let mut l = SlidingCounter::new(4, 1000);
        assert_eq!((0..9).filter(|_| l.check(500)).count(), 4);
        // At 1500 half of the previous window is in view: 4 * 0.5 = 2, so two more fit under a limit of 4.
        assert_eq!((0..9).filter(|_| l.check(1500)).count(), 2);
        // After a whole idle window nothing is left to weigh.
        assert_eq!((0..9).filter(|_| l.check(3500)).count(), 4);
    }
}
