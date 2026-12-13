//! One limiter per key (a tenant, a user, an IP address), with idle keys swept away so the map cannot grow
//! without bound.

use std::collections::HashMap;

use crate::Limiter;

// ---- per-key wrapper: one limiter per tenant, idle keys swept so the map cannot grow without bound ----
pub struct KeyedLimiter<L, F: Fn() -> L> {
    make: F,
    idle_ms: u64,
    clock_ms: u64, // latest time seen from any key; everything below runs on it, so it never goes back
    last_sweep: u64,
    entries: HashMap<u32, (L, u64)>, // limiter + last-seen time
}
impl<L: Limiter, F: Fn() -> L> KeyedLimiter<L, F> {
    pub fn new(make: F, idle_ms: u64) -> Self {
        Self {
            make,
            idle_ms,
            clock_ms: 0,
            last_sweep: 0,
            entries: HashMap::new(),
        }
    }
    pub fn check(&mut self, key: u32, now_ms: u64) -> bool {
        self.clock_ms = self.clock_ms.max(now_ms);
        let now_ms = self.clock_ms;
        self.sweep_if_due(now_ms);
        let (limiter, seen) = self
            .entries
            .entry(key)
            .or_insert_with(|| ((self.make)(), now_ms));
        *seen = now_ms;
        limiter.check(now_ms)
    }
    /// Dropping a key forgets its state, which is safe only once a fresh limiter would behave the same. So a key is kept
    /// for `idle_ms` or the limiter's `recovery_ms`, whichever is longer: a short `idle_ms` cannot hand quota back.
    fn sweep_if_due(&mut self, now_ms: u64) {
        if now_ms - self.last_sweep >= self.idle_ms {
            let idle = self.idle_ms;
            self.entries
                .retain(|_, (l, seen)| now_ms - *seen < idle.max(l.recovery_ms()));
            self.last_sweep = now_ms;
        }
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FixedWindow, Gcra};

    #[test]
    fn keys_do_not_share_quota() {
        let mut k = KeyedLimiter::new(|| Gcra::new(1, 100), 1000);
        assert!(k.check(1, 0));
        assert!(!k.check(1, 0));
        assert!(k.check(2, 0));
    }

    #[test]
    fn a_key_is_kept_for_its_recovery_time_even_if_idle_ms_is_shorter() {
        // idle_ms is 1, but a fixed window needs a whole window before a fresh one is the same.
        let mut k = KeyedLimiter::new(|| FixedWindow::new(1, 1000), 1);
        assert!(k.check(1, 10));
        assert!(k.check(2, 500));
        assert_eq!(
            k.len(),
            2,
            "key 1 was seen 490 ms ago: too early to forget it"
        );
        assert!(!k.check(1, 999), "its count still holds");
        k.check(3, 5000);
        assert_eq!(k.len(), 1, "after a long gap only the new key is left");
    }

    #[test]
    fn a_time_earlier_than_any_seen_is_treated_as_the_latest() {
        let mut k = KeyedLimiter::new(|| FixedWindow::new(1, 1000), 1000);
        assert!(k.check(1, 5000));
        assert!(
            !k.check(1, 10),
            "going back to an old window does not reset the count"
        );
    }
}
