//! A mutex and a condition variable on the futex system call.
//!
//! A futex is a 32-bit word in user space plus two kernel operations: *wait* (sleep if the word still holds this value) and
//! *wake* (wake up to n sleepers). The kernel is entered only when a thread must sleep or when a sleeper must be woken, so a
//! lock that is not contended costs one atomic instruction and no system call. That is the core of `std::sync::Mutex` on
//! Linux, `parking_lot` and every pthread mutex.
//!
//! The mutex is the three-state design from Drepper's *Futexes Are Tricky*: 0 unlocked, 1 locked with no waiters, 2 locked
//! with possible waiters. `unlock` makes the wake call only if the state was 2, so a mutex that is never contended never
//! calls the kernel. The condition variable is a sequence number: `wait` reads it, unlocks, and sleeps *if the number has
//! not changed*; `notify` bumps the number and wakes. A notification that arrives between the unlock and the sleep changes the
//! number, so the kernel refuses to sleep and no wake-up is lost.
//!
//! The system call is Linux only (x86-64 and AArch64). On other systems `wait` yields and `wake` does nothing, which is
//! correct because every caller re-checks its condition, and slow because the waiter spins.

use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

static WAITS: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);

/// System calls made so far by every futex in the process: (wait calls, wake calls).
pub fn syscalls() -> (u64, u64) {
    (WAITS.load(Ordering::Relaxed), WAKES.load(Ordering::Relaxed))
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod sys {
    use std::sync::atomic::AtomicU32;
    extern "C" {
        fn syscall(number: i64, ...) -> i64;
    }
    #[cfg(target_arch = "x86_64")]
    const SYS_FUTEX: i64 = 202;
    #[cfg(target_arch = "aarch64")]
    const SYS_FUTEX: i64 = 98;
    const FUTEX_WAIT_PRIVATE: i32 = 128;
    const FUTEX_WAKE_PRIVATE: i32 = 129;

    /// Sleeps while `*word == expected`. Returns early if the value differs, if woken, or on a signal.
    pub fn wait(word: &AtomicU32, expected: u32) {
        // SAFETY: `word` is a valid, aligned u32 for the call; a null timeout means wait forever; the kernel reads the word
        // atomically and does not write to user memory for this operation.
        unsafe { syscall(SYS_FUTEX, word as *const AtomicU32, FUTEX_WAIT_PRIVATE, expected, std::ptr::null::<u8>()) };
    }

    pub fn wake(word: &AtomicU32, count: i32) {
        // SAFETY: as above; the kernel only uses the address as a key.
        unsafe { syscall(SYS_FUTEX, word as *const AtomicU32, FUTEX_WAKE_PRIVATE, count) };
    }
}

#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
mod sys {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub fn wait(word: &AtomicU32, expected: u32) {
        if word.load(Ordering::Relaxed) == expected {
            std::thread::yield_now();
        }
    }
    pub fn wake(_word: &AtomicU32, _count: i32) {}
}

fn wait(word: &AtomicU32, expected: u32) {
    WAITS.fetch_add(1, Ordering::Relaxed);
    sys::wait(word, expected);
}

fn wake(word: &AtomicU32, count: i32) {
    WAKES.fetch_add(1, Ordering::Relaxed);
    sys::wake(word, count);
}

pub struct Mutex<T> {
    state: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: the lock gives one thread at a time access to the value, so `T: Send` is enough to share the mutex.
unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

pub struct Guard<'a, T> {
    lock: &'a Mutex<T>,
}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex { state: AtomicU32::new(0), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        if self.state.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            self.lock_contended();
        }
        Guard { lock: self }
    }

    #[cold]
    fn lock_contended(&self) {
        // Mark the lock "locked with waiters" before sleeping, so that the holder knows to wake someone. We may
        // then wake up and find it free; we took it with state 2, which only costs the next unlock one spare wake call.
        loop {
            if self.state.swap(2, Ordering::Acquire) == 0 {
                return;
            }
            wait(&self.state, 2);
        }
    }

    fn unlock(&self) {
        if self.state.swap(0, Ordering::Release) == 2 {
            wake(&self.state, 1);
        }
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the guard proves the lock is held.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves the lock is held, and `&mut self` makes this the only reference through the guard.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.lock.unlock();
    }
}

#[derive(Default)]
pub struct Condvar {
    seq: AtomicU32,
}

impl Condvar {
    pub const fn new() -> Self {
        Condvar { seq: AtomicU32::new(0) }
    }

    /// Releases the lock, sleeps until notified (or spuriously), and takes the lock again. Callers loop on their condition.
    pub fn wait<'a, T>(&self, guard: Guard<'a, T>) -> Guard<'a, T> {
        let seen = self.seq.load(Ordering::Relaxed);
        let lock = guard.lock;
        drop(guard);
        wait(&self.seq, seen);
        lock.lock()
    }

    pub fn notify_one(&self) {
        self.seq.fetch_add(1, Ordering::Release);
        wake(&self.seq, 1);
    }

    pub fn notify_all(&self) {
        self.seq.fetch_add(1, Ordering::Release);
        wake(&self.seq, i32::MAX);
    }
}

/// A spin lock, for comparison: no system calls, and a waiter burns its core.
pub struct SpinLock<T> {
    locked: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: as for `Mutex`.
unsafe impl<T: Send> Sync for SpinLock<T> {}

pub struct SpinGuard<'a, T>(&'a SpinLock<T>);

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> Self {
        SpinLock { locked: AtomicU32::new(0), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> SpinGuard<'_, T> {
        // Test and test-and-set: spin on a plain load so the line stays shared until the lock looks free.
        while self.locked.compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            while self.locked.load(Ordering::Relaxed) != 0 {
                std::hint::spin_loop();
            }
        }
        SpinGuard(self)
    }
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the guard proves the lock is held.
        unsafe { &*self.0.value.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves the lock is held and is the only path to the value.
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.0.locked.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    // The syscall counters are process-wide, so tests that read them run one at a time.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn mutual_exclusion_holds_under_contention() {
        let _s = SERIAL.lock().unwrap();
        let m = Arc::new(Mutex::new(0u64));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let m = m.clone();
                std::thread::spawn(move || {
                    for _ in 0..200_000 {
                        *m.lock() += 1;
                    }
                })
            })
            .collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        assert_eq!(*m.lock(), 800_000);
    }

    #[test]
    fn an_uncontended_mutex_makes_no_system_calls() {
        let _s = SERIAL.lock().unwrap();
        let before = syscalls();
        let m = Mutex::new(0u32);
        for _ in 0..100_000 {
            *m.lock() += 1;
        }
        assert_eq!(syscalls(), before);
    }

    #[test]
    fn a_contended_mutex_sleeps_and_wakes() {
        if !cfg!(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))) {
            return;
        }
        let _s = SERIAL.lock().unwrap();
        let before = syscalls();
        let m = Arc::new(Mutex::new(0u64));
        let g = m.lock();
        let m2 = m.clone();
        let h = std::thread::spawn(move || *m2.lock() += 1);
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(g);
        h.join().unwrap();
        let after = syscalls();
        assert!(after.0 > before.0 && after.1 > before.1, "{before:?} -> {after:?}");
    }

    #[test]
    fn condvar_hands_values_over_without_losing_one() {
        let _s = SERIAL.lock().unwrap();
        let state = Arc::new((Mutex::new((0u64, false)), Condvar::new(), Condvar::new()));
        // Ping-pong: the producer sets a value and waits for it to be taken; the consumer sums what it takes.
        let (s2, total) = (state.clone(), 20_000u64);
        let consumer = std::thread::spawn(move || {
            let (m, ready, taken) = &*s2;
            let mut sum = 0;
            for _ in 0..total {
                let mut g = m.lock();
                while !g.1 {
                    g = ready.wait(g);
                }
                sum += g.0;
                g.1 = false;
                drop(g);
                taken.notify_one();
            }
            sum
        });
        let (m, ready, taken) = &*state;
        for i in 1..=total {
            let mut g = m.lock();
            while g.1 {
                g = taken.wait(g);
            }
            *g = (i, true);
            drop(g);
            ready.notify_one();
        }
        assert_eq!(consumer.join().unwrap(), total * (total + 1) / 2);
    }

    #[test]
    fn notify_all_wakes_every_waiter() {
        let _s = SERIAL.lock().unwrap();
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let s = state.clone();
                std::thread::spawn(move || {
                    let mut g = s.0.lock();
                    while !*g {
                        g = s.1.wait(g);
                    }
                })
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(30));
        *state.0.lock() = true;
        state.1.notify_all();
        hs.into_iter().for_each(|h| h.join().unwrap());
    }

    #[test]
    fn the_spin_lock_is_also_exclusive() {
        let l = Arc::new(SpinLock::new(0u64));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let l = l.clone();
                std::thread::spawn(move || {
                    for _ in 0..100_000 {
                        *l.lock() += 1;
                    }
                })
            })
            .collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
        assert_eq!(*l.lock(), 400_000);
    }
}
