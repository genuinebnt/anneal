//! A limit on requests IN FLIGHT, not requests per second. A [`Permit`] is a guard: dropping it frees the slot on
//! every exit path, panics included. The limit itself adapts with AIMD (additive increase, multiplicative
//! decrease), and the limit and the count share one atomic word so admission always sees the current limit.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

// ---- concurrency limiter: caps requests IN FLIGHT (not per time). RAII permit releases on Drop ----
struct Shared {
    /// limit in the high 32 bits, requests in flight in the low 32. Admission compares the two, so they must change as one:
    /// with two atomics the limit can drop between reading it and taking the slot.
    state: AtomicU64,
    min: usize,
    max: usize,
}
#[derive(Clone)]
pub struct ConcurrencyLimiter(Arc<Shared>);
pub struct Permit(Arc<Shared>);

fn pack(limit: usize, in_flight: usize) -> u64 {
    (limit as u64) << 32 | in_flight as u64
}
fn unpack(state: u64) -> (usize, usize) {
    ((state >> 32) as usize, (state & u32::MAX as u64) as usize)
}

impl ConcurrencyLimiter {
    pub fn new(limit: usize, min: usize, max: usize) -> Self {
        assert!(limit.max(max).max(min) <= u32::MAX as usize);
        Self(Arc::new(Shared {
            state: AtomicU64::new(pack(limit, 0)),
            min,
            max,
        }))
    }
    pub fn try_acquire(&self) -> Option<Permit> {
        self.try_acquire_observed(|| {})
    }
    /// `after_read` runs between reading the state and trying to change it: the self-check uses it to change the limit at
    /// exactly that point, without threads or timing.
    pub(crate) fn try_acquire_observed(&self, mut after_read: impl FnMut()) -> Option<Permit> {
        // fetch_update is a CAS loop. If anything changed since the read (a slot or the limit), it decides again.
        self.0
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                after_read();
                let (limit, n) = unpack(state);
                (n < limit).then(|| pack(limit, n + 1))
            })
            .ok()?;
        Some(Permit(Arc::clone(&self.0)))
    }
    pub fn in_flight(&self) -> usize {
        unpack(self.0.state.load(Ordering::Acquire)).1
    }
    pub fn limit(&self) -> usize {
        unpack(self.0.state.load(Ordering::Acquire)).0
    }
    fn update_limit(&self, f: impl Fn(usize) -> usize) {
        let _ = self
            .0
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                let (limit, n) = unpack(state);
                Some(pack(f(limit), n))
            });
    }
    /// AIMD: probe gently upwards (+1) on success...
    pub fn on_success(&self) {
        self.update_limit(|l| (l + 1).min(self.0.max));
    }
    /// ...but back off fast (halve) on overload, as TCP congestion control does.
    pub fn on_overload(&self) {
        self.update_limit(|l| (l / 2).max(self.0.min));
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        // the count is the low half and is at least 1 while a permit lives, so this never borrows from the limit
        self.0.state.fetch_sub(1, Ordering::Release); // runs on every exit path, including panics
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_and_count_share_one_word() {
        assert_eq!(unpack(pack(7, 3)), (7, 3));
        assert_eq!(
            unpack(pack(u32::MAX as usize, u32::MAX as usize)),
            (u32::MAX as usize, u32::MAX as usize)
        );
    }

    #[test]
    fn aimd_adds_one_on_success_and_halves_on_overload_within_bounds() {
        let cl = ConcurrencyLimiter::new(8, 3, 9);
        cl.on_success();
        cl.on_success();
        assert_eq!(cl.limit(), 9, "capped at max");
        cl.on_overload();
        cl.on_overload();
        assert_eq!(cl.limit(), 3, "9 / 2 = 4, then 4 / 2 = 2 is raised to min");
    }

    #[test]
    fn a_permit_is_released_on_a_panic_too() {
        let cl = ConcurrencyLimiter::new(1, 1, 1);
        let inner = cl.clone();
        let r = std::panic::catch_unwind(move || {
            let _permit = inner.try_acquire().unwrap();
            panic!("the request failed");
        });
        assert!(r.is_err());
        assert_eq!(cl.in_flight(), 0);
    }

    #[test]
    fn lowering_the_limit_does_not_revoke_held_permits() {
        let cl = ConcurrencyLimiter::new(4, 1, 4);
        let held: Vec<_> = (0..4).map(|_| cl.try_acquire().unwrap()).collect();
        cl.on_overload();
        assert_eq!((cl.limit(), cl.in_flight()), (2, 4));
        assert!(cl.try_acquire().is_none());
        drop(held);
        assert!(cl.try_acquire().is_some());
    }
}
