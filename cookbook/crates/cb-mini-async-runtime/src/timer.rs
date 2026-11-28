//! The timer: an injectable clock (real, or manual for tests) and the pending deadlines in a `BTreeMap`.
//!
//! A map rather than a heap, so a dropped `Sleep` leaves at once. A driver thread sleeps until the next deadline; a
//! single-threaded runtime fires due timers itself.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::task::Waker;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

pub enum Clock {
    Real(Instant),
    Manual(AtomicU64),
}
impl Clock {
    pub fn manual() -> Clock {
        Clock::Manual(AtomicU64::new(0))
    }
    fn now(&self) -> u64 {
        match self {
            Clock::Real(t0) => t0.elapsed().as_nanos() as u64,
            Clock::Manual(n) => n.load(SeqCst),
        }
    }
    fn advance(&self, d: Duration) {
        match self {
            Clock::Manual(n) => {
                n.fetch_add(d.as_nanos() as u64, SeqCst);
            }
            Clock::Real(_) => panic!("cannot advance a real clock"),
        }
    }
}

pub(crate) struct TimerState {
    pub(crate) fired: AtomicBool,
    pub(crate) waker: Mutex<Option<Waker>>,
}
/// (deadline, sequence number): the map's order is firing order, equal deadlines first come first served.
pub(crate) type TimerKey = (u64, u64);
pub(crate) struct TimerInner {
    pending: BTreeMap<TimerKey, Arc<TimerState>>,
    seq: u64,
}
/// A map rather than a heap, so that dropping a `Sleep` can remove its entry at once.
/// No `TimerState` is dropped while `inner` is locked: its waker may own a task whose destructor cancels a sleep.
pub(crate) struct Timer {
    pub(crate) clock: Clock,
    pub(crate) inner: Mutex<TimerInner>,
    pub(crate) cv: Condvar,
}
impl Timer {
    pub(crate) fn new(clock: Clock) -> Arc<Timer> {
        Arc::new(Timer {
            clock,
            inner: Mutex::new(TimerInner {
                pending: BTreeMap::new(),
                seq: 0,
            }),
            cv: Condvar::new(),
        })
    }
    pub(crate) fn now(&self) -> u64 {
        self.clock.now()
    }
    /// Moves a manual clock and wakes what became due, so that a `block_on` asleep on another thread hears of it.
    pub(crate) fn advance(&self, d: Duration) {
        self.clock.advance(d);
        self.fire_due();
    }
    pub(crate) fn insert(&self, deadline: u64, st: Arc<TimerState>) -> TimerKey {
        let mut g = self.inner.lock();
        g.seq += 1;
        let key = (deadline, g.seq);
        g.pending.insert(key, st);
        self.cv.notify_one(); // the driver may be sleeping towards a later deadline
        key
    }
    pub(crate) fn cancel(&self, key: TimerKey) {
        let removed = self.inner.lock().pending.remove(&key);
        drop(removed); // after the lock is released
    }
    pub(crate) fn pending(&self) -> usize {
        self.inner.lock().pending.len()
    }
    pub(crate) fn clear(&self) {
        let all = std::mem::take(&mut self.inner.lock().pending);
        drop(all);
    }
    fn take_due(g: &mut TimerInner, now: u64) -> Vec<Arc<TimerState>> {
        let mut due = Vec::new();
        while let Some(entry) = g.pending.first_entry() {
            if entry.key().0 > now {
                break;
            }
            let st = entry.remove();
            st.fired.store(true, SeqCst);
            due.push(st);
        }
        due
    }
    /// Call without any lock held: wake() may re-enter the scheduler and the timer.
    fn wake(due: Vec<Arc<TimerState>>) -> usize {
        let mut woken = 0;
        for st in due {
            let waker = st.waker.lock().take();
            if let Some(w) = waker {
                w.wake();
                woken += 1;
            }
        }
        woken
    }
    /// Fires everything due at the clock's current time (in deadline order); returns how many wakers were woken.
    pub(crate) fn fire_due(&self) -> usize {
        let due = Self::take_due(&mut self.inner.lock(), self.now());
        Self::wake(due)
    }
    pub(crate) fn next_deadline(&self) -> Option<u64> {
        self.inner.lock().pending.keys().next().map(|k| k.0)
    }
    pub(crate) fn run_driver(&self, stop: &AtomicBool) {
        let mut g = self.inner.lock();
        while !stop.load(SeqCst) {
            let now = self.now();
            let due = Self::take_due(&mut g, now);
            if !due.is_empty() {
                drop(g);
                Self::wake(due);
                g = self.inner.lock();
                continue;
            }
            match g.pending.keys().next().map(|k| k.0) {
                Some(d) => {
                    let _ = self
                        .cv
                        .wait_for(&mut g, Duration::from_nanos(d.saturating_sub(now).max(1)));
                }
                None => self.cv.wait(&mut g),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Wake;

    /// A waker that writes its number into a shared log.
    struct Log(Arc<Mutex<Vec<usize>>>, usize);
    impl Wake for Log {
        fn wake(self: Arc<Self>) {
            self.0.lock().push(self.1);
        }
    }

    #[test]
    fn equal_deadlines_fire_in_order_and_a_cancelled_one_never_fires() {
        let timer = Timer::new(Clock::manual());
        let log = Arc::new(Mutex::new(Vec::new()));
        let keys: Vec<TimerKey> = (0..3)
            .map(|i| {
                let st = Arc::new(TimerState {
                    fired: AtomicBool::new(false),
                    waker: Mutex::new(Some(Waker::from(Arc::new(Log(log.clone(), i))))),
                });
                timer.insert(5, st)
            })
            .collect();
        timer.cancel(keys[1]);
        assert_eq!(timer.pending(), 2);
        timer.advance(Duration::from_nanos(4));
        assert!(log.lock().is_empty(), "a timer fired early");
        timer.advance(Duration::from_nanos(1));
        assert_eq!(
            *log.lock(),
            [0, 2],
            "first come, first served; the cancelled one is gone"
        );
        assert_eq!(timer.pending(), 0);
    }

    #[test]
    #[should_panic(expected = "cannot advance a real clock")]
    fn a_real_clock_cannot_be_moved() {
        Clock::Real(Instant::now()).advance(Duration::from_secs(1));
    }
}
