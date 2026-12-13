//! vmcache: page ids work as addresses (`base + pid * PAGE`), and the cache decides what is resident through the
//! state words.
//!
//! - Optimistic reads write NOTHING: read the word, copy the data, read the word again. Every exclusive unlock and
//!   every eviction bumps the version, so a changed or dropped page is never accepted.
//! - Clock on the state word: Unlocked -> Marked on the first visit, evicted if still Marked on the next.
//!
//! `std` has no mmap, so the "virtual region" is one slot per page, `madvise` writes POISON, and the physical budget
//! is a fixed number of resident slots. Page words are `AtomicU64`s, which keeps the seqlock race free of undefined
//! behaviour in safe Rust.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering, fence};

use crate::vmcache::page::{
    EVICTED, LOCKED, MARKED, MAX_SHARED, POISON, PageData, WORDS, make_page, state_of, verify_page,
    version_of, word,
};

#[derive(Default)]
pub(crate) struct VmStats {
    pub(crate) faults: AtomicU64,
    pub(crate) evictions: AtomicU64,
    pub(crate) writebacks: AtomicU64,
    pub(crate) optimistic_ok: AtomicU64,
    pub(crate) optimistic_retry: AtomicU64,
}
/// `pages` page-state words over a simulated virtual region, with room for `capacity` resident pages.
pub struct VmCache {
    pub(crate) state: Vec<AtomicU64>,
    mem: Vec<[AtomicU64; WORDS]>, // the "virtual region": slot i is the address of page i
    dirty: Vec<AtomicU64>,
    pub(crate) disk: Vec<Mutex<PageData>>,
    resident: Vec<AtomicUsize>, // PHYSICAL budget: slot holds pid + 1, or 0. vmcache uses a lock-free hash set here.
    hand: AtomicUsize,
    shared_holders: Vec<AtomicUsize>, // instrumentation only: who is really reading under a shared latch
    pub(crate) st: VmStats,
}
impl VmCache {
    pub fn new(pages: usize, capacity: usize) -> VmCache {
        VmCache {
            state: (0..pages)
                .map(|_| AtomicU64::new(word(EVICTED, 0)))
                .collect(),
            mem: (0..pages)
                .map(|_| std::array::from_fn(|_| AtomicU64::new(POISON)))
                .collect(),
            dirty: (0..pages).map(|_| AtomicU64::new(0)).collect(),
            disk: (0..pages)
                .map(|p| Mutex::new(make_page(p as u64, 0)))
                .collect(),
            resident: (0..capacity).map(|_| AtomicUsize::new(0)).collect(),
            hand: AtomicUsize::new(0),
            shared_holders: (0..pages).map(|_| AtomicUsize::new(0)).collect(),
            st: VmStats::default(),
        }
    }
    /// A plain copy of the page's memory, with no latch and no validation.
    pub(crate) fn copy_out(&self, pid: usize) -> PageData {
        std::array::from_fn(|i| self.mem[pid][i].load(Ordering::Relaxed))
    }
    fn copy_in(&self, pid: usize, d: &PageData) {
        for (dst, &v) in self.mem[pid].iter().zip(d) {
            dst.store(v, Ordering::Relaxed);
        }
    }
    fn cas(&self, pid: usize, old: u64, new: u64) -> bool {
        let ok = self.state[pid]
            .compare_exchange(old, new, Ordering::Acquire, Ordering::Relaxed)
            .is_ok();
        if ok && state_of(new) == LOCKED {
            fence(Ordering::Release); // data stores made under the latch must not be seen before the Locked word
        }
        ok
    }
    /// Exclusive latch; faults the page in if necessary.
    pub(crate) fn lock_exclusive(&self, pid: usize) {
        let mut spins = 0u32;
        loop {
            let w = self.state[pid].load(Ordering::Relaxed);
            match state_of(w) {
                0 | MARKED if self.cas(pid, w, word(LOCKED, version_of(w))) => return,
                EVICTED if self.cas(pid, w, word(LOCKED, version_of(w))) => {
                    self.fault_in(pid);
                    return;
                }
                _ => backoff(&mut spins),
            }
        }
    }
    /// Releases the exclusive latch and bumps the version.
    pub(crate) fn unlock_exclusive(&self, pid: usize) {
        let w = self.state[pid].load(Ordering::Relaxed);
        assert_eq!(state_of(w), LOCKED);
        self.state[pid].store(word(0, version_of(w) + 1), Ordering::Release); // NEW VERSION
    }
    /// Caller holds the exclusive latch on `pid`, whose memory is currently not backed.
    fn fault_in(&self, pid: usize) {
        self.claim_physical_slot(pid);
        let d = *self.disk[pid].lock().unwrap(); // pread
        self.copy_in(pid, &d);
        self.dirty[pid].store(0, Ordering::Relaxed);
        self.st.faults.fetch_add(1, Ordering::Relaxed);
    }
    /// Take a free physical slot, or evict somebody and take theirs. This bounds the resident set by construction.
    fn claim_physical_slot(&self, pid: usize) {
        let mut spins = 0u32;
        loop {
            let i = self.hand.fetch_add(1, Ordering::Relaxed) % self.resident.len();
            let occupant = self.resident[i].load(Ordering::Acquire);
            if occupant == 0 {
                if self.resident[i]
                    .compare_exchange(0, pid + 1, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
                {
                    return;
                }
            } else if self.clock_visit(i, occupant - 1, pid + 1) {
                return;
            }
            if i == 0 {
                backoff(&mut spins);
            }
        }
    }
    /// One clock step on the page in physical slot `i`. Returns true if it was evicted and the slot now holds `replacement`.
    fn clock_visit(&self, i: usize, victim: usize, replacement: usize) -> bool {
        let w = self.state[victim].load(Ordering::Relaxed);
        match state_of(w) {
            0 => {
                self.cas(victim, w, word(MARKED, version_of(w))); // first visit: same version, optimistic readers unaffected
                false
            }
            MARKED => {
                if !self.cas(victim, w, word(LOCKED, version_of(w))) {
                    return false;
                }
                // `occupant` was read before we owned the page: it may have been evicted and faulted into another slot since
                if self.resident[i].load(Ordering::Acquire) != victim + 1 {
                    self.state[victim].store(word(MARKED, version_of(w)), Ordering::Release);
                    return false;
                }
                assert_eq!(
                    self.shared_holders[victim].load(Ordering::SeqCst),
                    0,
                    "evicting page {victim} while it is latched"
                );
                if self.dirty[victim].swap(0, Ordering::Relaxed) != 0 {
                    *self.disk[victim].lock().unwrap() = self.copy_out(victim);
                    self.st.writebacks.fetch_add(1, Ordering::Relaxed);
                }
                self.copy_in(victim, &[POISON; WORDS]); // madvise(DONTNEED)
                self.resident[i].store(replacement, Ordering::Release);
                self.state[victim].store(word(EVICTED, version_of(w) + 1), Ordering::Release);
                self.st.evictions.fetch_add(1, Ordering::Relaxed);
                true
            }
            _ => false, // shared, locked or already on its way out: not a candidate
        }
    }
    fn write(&self, pid: usize, f: impl FnOnce(&mut PageData)) {
        self.lock_exclusive(pid);
        let mut d = self.copy_out(pid);
        f(&mut d);
        self.copy_in(pid, &d);
        self.dirty[pid].store(1, Ordering::Relaxed);
        self.unlock_exclusive(pid);
    }
    /// Under the exclusive latch: verify the page and bump its update counter.
    pub fn increment(&self, pid: usize) {
        self.write(pid, |d| {
            let c = verify_page(pid as u64, d);
            *d = make_page(pid as u64, c + 1);
        });
    }
    /// One optimistic attempt. `between` runs after the data was copied and before validation (a hook for tests).
    /// The copy may be garbage; it is returned only if the state word proves nothing happened meanwhile.
    pub fn try_optimistic(&self, pid: usize, between: impl FnOnce()) -> Option<PageData> {
        let before = self.state[pid].load(Ordering::Acquire);
        match state_of(before) {
            LOCKED | EVICTED => return None,
            MARKED => {
                self.cas(pid, before, word(0, version_of(before))); // "I used it": clears the clock mark
                return None;
            }
            _ => {}
        }
        let copy = self.copy_out(pid);
        between();
        fence(Ordering::Acquire); // the data loads happen before the re-check
        let after = self.state[pid].load(Ordering::Relaxed);
        // shared latches change the state byte but not the data, so only version + "not locked / evicted" matter
        (version_of(after) == version_of(before) && !matches!(state_of(after), LOCKED | EVICTED))
            .then_some(copy)
    }
    /// Optimistic reads until one validates, faulting the page in if it was evicted.
    pub fn optimistic_read(&self, pid: usize) -> PageData {
        let mut spins = 0u32;
        loop {
            if let Some(d) = self.try_optimistic(pid, || {}) {
                self.st.optimistic_ok.fetch_add(1, Ordering::Relaxed);
                return d;
            }
            self.st.optimistic_retry.fetch_add(1, Ordering::Relaxed);
            if state_of(self.state[pid].load(Ordering::Relaxed)) == EVICTED {
                self.lock_exclusive(pid); // fault it in
                self.unlock_exclusive(pid);
            } else {
                backoff(&mut spins);
            }
        }
    }
    /// Shared latch: the page cannot be written or evicted until [`VmCache::unlock_shared`].
    pub fn lock_shared(&self, pid: usize) {
        let mut spins = 0u32;
        loop {
            let w = self.state[pid].load(Ordering::Relaxed);
            match state_of(w) {
                s @ 0..MAX_SHARED if self.cas(pid, w, word(s + 1, version_of(w))) => break,
                MARKED if self.cas(pid, w, word(1, version_of(w))) => break,
                EVICTED => {
                    self.lock_exclusive(pid);
                    self.unlock_exclusive(pid);
                }
                _ => backoff(&mut spins),
            }
        }
        self.shared_holders[pid].fetch_add(1, Ordering::SeqCst);
    }
    /// Releases one shared latch.
    pub fn unlock_shared(&self, pid: usize) {
        self.shared_holders[pid].fetch_sub(1, Ordering::SeqCst);
        loop {
            let w = self.state[pid].load(Ordering::Relaxed);
            assert!(
                (1..=MAX_SHARED).contains(&state_of(w)),
                "unlock_shared in state {}",
                state_of(w)
            );
            if self.state[pid]
                .compare_exchange(
                    w,
                    word(state_of(w) - 1, version_of(w)),
                    Ordering::Release,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                return;
            }
        }
    }
    /// The pages that hold a physical slot right now.
    pub fn resident_pages(&self) -> Vec<usize> {
        self.resident
            .iter()
            .filter_map(|s| s.load(Ordering::SeqCst).checked_sub(1))
            .collect()
    }
    /// Quiescent check, then write every dirty page back.
    pub(crate) fn check_and_flush(&self) {
        let mut res = self.resident_pages();
        res.sort_unstable();
        let by_state: Vec<usize> = (0..self.state.len())
            .filter(|&p| state_of(self.state[p].load(Ordering::SeqCst)) != EVICTED)
            .collect();
        assert_eq!(res, by_state, "physical slots and page states disagree");
        for p in 0..self.state.len() {
            let s = state_of(self.state[p].load(Ordering::SeqCst));
            assert!(
                s == 0 || s == MARKED || s == EVICTED,
                "page {p} left latched (state {s})"
            );
            if s != EVICTED && self.dirty[p].swap(0, Ordering::SeqCst) != 0 {
                *self.disk[p].lock().unwrap() = self.copy_out(p);
            }
        }
    }
}
fn backoff(spins: &mut u32) {
    *spins += 1;
    if *spins < 16 {
        std::hint::spin_loop();
    } else {
        std::thread::yield_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_optimistic_read_writes_nothing_to_the_state_word() {
        let vm = VmCache::new(8, 4);
        vm.increment(2);
        let before = vm.state[2].load(Ordering::SeqCst);
        assert_eq!(verify_page(2, &vm.optimistic_read(2)), 1);
        assert_eq!(vm.state[2].load(Ordering::SeqCst), before);
    }

    #[test]
    fn every_exclusive_unlock_bumps_the_version() {
        let vm = VmCache::new(8, 4);
        vm.lock_exclusive(1);
        vm.unlock_exclusive(1);
        let v = version_of(vm.state[1].load(Ordering::SeqCst));
        vm.increment(1);
        assert_eq!(version_of(vm.state[1].load(Ordering::SeqCst)), v + 1);
    }

    #[test]
    fn the_resident_set_never_exceeds_the_physical_budget() {
        let vm = VmCache::new(64, 4);
        for p in 0..64 {
            vm.increment(p);
            assert!(vm.resident_pages().len() <= 4);
        }
        vm.check_and_flush();
        for p in 0..64 {
            assert_eq!(
                verify_page(p as u64, &vm.disk[p].lock().unwrap()),
                1,
                "page {p}"
            );
        }
    }
}
