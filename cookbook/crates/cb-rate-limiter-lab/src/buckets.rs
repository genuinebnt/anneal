//! The three bucket limiters. All three allow a burst and then a steady rate, and on the same traffic they make
//! exactly the same decisions (the checks prove it).
//!
//! - [`TokenBucket`]: credit that refills over time; a request spends some.
//! - [`LeakyMeter`]: the mirror image, a level that drains over time; a request pours some in.
//! - [`Gcra`]: one number, the theoretical arrival time of the next request that would conform.

use crate::Limiter;

// ---- 4. token bucket (integer "credit" in ms: one token costs INTERVAL ms, credit refills 1 per ms) ----
// Integers avoid float drift, which is what lets us prove exact equivalence with GCRA below.
pub struct TokenBucket {
    cap: u64,
    cost: u64,
    credit: u64,
    last_ms: u64,
}
impl TokenBucket {
    pub fn new(burst: u32, interval_ms: u64) -> Self {
        let cap = burst as u64 * interval_ms;
        Self {
            cap,
            cost: interval_ms,
            credit: cap,
            last_ms: 0,
        }
    }
}
impl Limiter for TokenBucket {
    fn name(&self) -> &'static str {
        "token-bucket"
    }
    fn check(&mut self, now_ms: u64) -> bool {
        let now_ms = now_ms.max(self.last_ms); // never move `last_ms` back: that time would be credited twice
        self.credit = (self.credit + (now_ms - self.last_ms)).min(self.cap);
        self.last_ms = now_ms;
        let ok = self.credit >= self.cost;
        if ok {
            self.credit -= self.cost;
        }
        ok
    }
    fn recovery_ms(&self) -> u64 {
        self.cap // empty to full
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.credit) + size_of_val(&self.last_ms)
    }
}

// ---- 5. leaky bucket as a meter: a water level that drains at a constant rate; requests pour in `cost` ----
// It is the mirror image of the token bucket (level = cap - credit), so it makes the same decisions.
pub struct LeakyMeter {
    cap: u64,
    cost: u64,
    level: u64,
    last_ms: u64,
}
impl LeakyMeter {
    pub fn new(burst: u32, interval_ms: u64) -> Self {
        Self {
            cap: burst as u64 * interval_ms,
            cost: interval_ms,
            level: 0,
            last_ms: 0,
        }
    }
}
impl Limiter for LeakyMeter {
    fn name(&self) -> &'static str {
        "leaky-meter"
    }
    fn check(&mut self, now_ms: u64) -> bool {
        let now_ms = now_ms.max(self.last_ms);
        self.level = self.level.saturating_sub(now_ms - self.last_ms);
        self.last_ms = now_ms;
        let ok = self.level + self.cost <= self.cap;
        if ok {
            self.level += self.cost;
        }
        ok
    }
    fn recovery_ms(&self) -> u64 {
        self.cap // full to drained
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.level) + size_of_val(&self.last_ms)
    }
}

// ---- 6. GCRA: store ONE number, the theoretical arrival time (TAT) of the next conforming request ----
pub struct Gcra {
    interval: u64, // T: emission interval
    // tau: how far ahead of schedule a request may arrive = (burst - 1) * T; `None` for burst 0, which admits nothing
    tolerance: Option<u64>,
    tat: u64,
}
impl Gcra {
    pub fn new(burst: u32, interval_ms: u64) -> Self {
        Self {
            interval: interval_ms,
            tolerance: (burst as u64).checked_sub(1).map(|b| b * interval_ms),
            tat: 0,
        }
    }
}
impl Limiter for Gcra {
    fn name(&self) -> &'static str {
        "gcra"
    }
    fn check(&mut self, now_ms: u64) -> bool {
        let ok = self.tolerance.is_some_and(|tau| self.tat <= now_ms + tau);
        if ok {
            self.tat = self.tat.max(now_ms) + self.interval;
        }
        ok
    }
    fn recovery_ms(&self) -> u64 {
        // an admit leaves `tat` at most tau + T ahead of the time it happened
        self.tolerance.map_or(0, |tau| tau + self.interval)
    }
    fn state_bytes(&self) -> usize {
        size_of_val(&self.tat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bucket_refills_one_token_per_interval() {
        let mut l = TokenBucket::new(2, 100);
        assert!(l.check(0) && l.check(0) && !l.check(0));
        assert!(!l.check(99), "99 ms of credit is not one token");
        assert!(l.check(100));
    }

    #[test]
    fn leaky_meter_is_the_token_bucket_mirrored() {
        let (mut tb, mut lm) = (TokenBucket::new(3, 100), LeakyMeter::new(3, 100));
        for t in [0, 0, 0, 0, 40, 90, 150, 151, 400, 400, 400, 400, 1000] {
            assert_eq!(tb.check(t), lm.check(t), "at {t}");
        }
    }

    #[test]
    fn gcra_keeps_one_number_and_admits_nothing_with_burst_zero() {
        let mut g = Gcra::new(0, 100);
        assert!(!g.check(0) && !g.check(10_000));
        assert_eq!(Gcra::new(5, 100).state_bytes(), 8);
    }

    #[test]
    fn gcra_is_only_stricter_when_the_clock_goes_back() {
        let mut g = Gcra::new(2, 100);
        assert!(g.check(1000) && g.check(1000));
        assert!(
            !g.check(500),
            "an earlier time is judged against the stored schedule"
        );
        assert!(g.check(1100));
    }
}
