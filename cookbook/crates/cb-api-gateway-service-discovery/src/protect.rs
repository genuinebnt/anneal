//! When to stop sending. A circuit BREAKER per instance (closed, open, half-open) whose permits carry an epoch, so
//! a stale result cannot close it; a RETRY BUDGET that lets retries add at most a fraction of the original traffic;
//! and HEDGING, a second copy of a slow idempotent read.

use std::collections::VecDeque;

use crate::Rng;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum State {
    Closed,
    Open { until: u64 },
    HalfOpen { admitted: u32, succeeded: u32 },
}

#[derive(Default, Debug)]
pub(crate) struct BreakerMetrics {
    pub(crate) opened: u32,
    pub(crate) half_opened: u32,
    pub(crate) closed: u32,
    rejected: u64,
    pub(crate) stale_ignored: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Permit {
    pub(crate) epoch: u64,
}
pub(crate) struct Breaker {
    pub(crate) state: State,
    window: VecDeque<bool>, // true = failure
    epoch: u64,
    pub(crate) metrics: BreakerMetrics,
}

impl Breaker {
    const WINDOW: usize = 20;
    const MIN_VOLUME: usize = 10;
    const FAIL_PERCENT: usize = 50;
    const COOLDOWN: u64 = 500;
    const PROBES: u32 = 3;
    pub(crate) fn new() -> Self {
        Breaker {
            state: State::Closed,
            window: VecDeque::new(),
            epoch: 0,
            metrics: BreakerMetrics::default(),
        }
    }
    fn transition(&mut self, to: State) {
        match to {
            State::Open { .. } => self.metrics.opened += 1,
            State::HalfOpen { .. } => self.metrics.half_opened += 1,
            State::Closed => self.metrics.closed += 1,
        }
        self.state = to;
        self.epoch += 1;
        self.window.clear();
    }
    /// Whether a call COULD be admitted (used to filter balancer candidates without consuming a probe slot).
    pub(crate) fn available(&self, now: u64) -> bool {
        match self.state {
            State::Closed => true,
            State::Open { until } => now >= until,
            State::HalfOpen { admitted, .. } => admitted < Self::PROBES,
        }
    }
    pub(crate) fn acquire(&mut self, now: u64) -> Option<Permit> {
        if let State::Open { until } = self.state
            && now >= until
        {
            self.transition(State::HalfOpen {
                admitted: 0,
                succeeded: 0,
            });
        }
        let admit = self.available(now) && !matches!(self.state, State::Open { .. });
        if !admit {
            self.metrics.rejected += 1;
            return None;
        }
        if let State::HalfOpen { admitted, .. } = &mut self.state {
            *admitted += 1;
        }
        Some(Permit { epoch: self.epoch })
    }
    pub(crate) fn record(&mut self, permit: Permit, ok: bool, now: u64) {
        if permit.epoch != self.epoch {
            self.metrics.stale_ignored += 1;
            return;
        }
        match self.state {
            State::Closed => {
                self.window.push_back(!ok);
                if self.window.len() > Self::WINDOW {
                    self.window.pop_front();
                }
                let failures = self.window.iter().filter(|&&f| f).count();
                if self.window.len() >= Self::MIN_VOLUME
                    && failures * 100 >= self.window.len() * Self::FAIL_PERCENT
                {
                    self.transition(State::Open {
                        until: now + Self::COOLDOWN,
                    });
                }
            }
            State::HalfOpen {
                admitted,
                succeeded,
            } => {
                if !ok {
                    self.transition(State::Open {
                        until: now + Self::COOLDOWN,
                    });
                } else if succeeded + 1 == Self::PROBES {
                    self.transition(State::Closed);
                } else {
                    self.state = State::HalfOpen {
                        admitted,
                        succeeded: succeeded + 1,
                    };
                }
            }
            State::Open { .. } => {
                unreachable!("opening bumps the epoch, so no permit of this epoch exists")
            }
        }
    }
}

// ---- 5b. retry budget

/// Integer token bucket in thousandths of a retry: each ORIGINAL request deposits `per_request`, each retry costs 1000.
pub struct RetryBudget {
    millis: u64,
    per_request: u64,
    cap: u64,
}

impl RetryBudget {
    pub fn new(percent: u64, burst: u64) -> Self {
        RetryBudget {
            millis: burst * 1000,
            per_request: percent * 10,
            cap: burst * 1000,
        }
    }
    pub fn on_request(&mut self) {
        self.millis = (self.millis + self.per_request).min(self.cap);
    }
    pub fn try_retry(&mut self) -> bool {
        let ok = self.millis >= 1000;
        if ok {
            self.millis -= 1000;
        }
        ok
    }
}

// ---- 5c. hedging

pub(crate) fn latency(r: &mut Rng) -> u64 {
    if r.below(100) < 3 {
        200 + r.below(300)
    } else {
        5 + r.below(15)
    }
}

/// Send a second copy if the first has not answered after `delay`; take whichever finishes first.
/// Returns (latency seen by the caller, copies sent).
pub(crate) fn hedged(delay: u64, r: &mut Rng) -> (u64, u32) {
    let first = latency(r);
    if first <= delay {
        (first, 1)
    } else {
        (first.min(delay + latency(r)), 2)
    }
}
pub(crate) fn percentile(sorted: &[u64], p: f64) -> u64 {
    sorted[((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_open_breaker_admits_only_its_probes() {
        let mut b = Breaker::new();
        b.transition(State::Open { until: 10 });
        assert!(!b.available(9) && b.acquire(9).is_none());
        let probes: Vec<Permit> = (0..Breaker::PROBES)
            .map(|_| b.acquire(10).unwrap())
            .collect();
        assert!(b.acquire(10).is_none());
        probes.into_iter().for_each(|p| b.record(p, true, 11));
        assert_eq!(b.state, State::Closed);
    }

    #[test]
    fn the_retry_budget_never_banks_more_than_its_burst() {
        let mut b = RetryBudget::new(50, 2);
        (0..100).for_each(|_| b.on_request());
        assert_eq!((0..10).filter(|_| b.try_retry()).count(), 2);
    }

    #[test]
    fn percentile_uses_the_nearest_rank() {
        let v: Vec<u64> = (1..=100).collect();
        assert_eq!(
            (
                percentile(&v, 0.95),
                percentile(&v, 0.0),
                percentile(&v, 1.0)
            ),
            (95, 1, 100)
        );
    }
}
