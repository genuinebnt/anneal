//! Checks for Part B: deterministic interleavings (a write, an eviction, or an evict and reload in the middle of an
//! optimistic read must be rejected; shared latches pin), then 8 threads on 512 pages with 64 physical slots.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::Rng;
use crate::vmcache::cache::VmCache;
use crate::vmcache::page::{EVICTED, state_of, verify_page};

/// Touch other pages until `pid` has been evicted (or give up after `rounds` faults).
fn pressure(vm: &VmCache, avoid: usize, rounds: usize) {
    for k in 0..rounds {
        let other = k % vm.state.len();
        if other != avoid {
            vm.lock_exclusive(other);
            vm.unlock_exclusive(other);
        }
    }
}

pub fn check_vmcache_interleavings() -> Vec<String> {
    let mut report = Vec::new();
    let vm = VmCache::new(32, 4);
    vm.increment(5);
    // 1. quiet page: the optimistic read succeeds and writes nothing to the state word
    let w = vm.state[5].load(Ordering::SeqCst);
    assert_eq!(
        verify_page(
            5,
            &vm.try_optimistic(5, || {}).expect("no concurrent change")
        ),
        1
    );
    assert_eq!(vm.state[5].load(Ordering::SeqCst), w);
    // 2. a writer in the middle of the read
    assert!(
        vm.try_optimistic(5, || vm.increment(5)).is_none(),
        "a concurrent write must invalidate the read"
    );
    // 3. eviction in the middle of the read (the copy may be poisoned)
    let r = vm.try_optimistic(5, || {
        pressure(&vm, 5, 200);
        assert_eq!(state_of(vm.state[5].load(Ordering::SeqCst)), EVICTED);
    });
    assert!(r.is_none(), "eviction must invalidate the read");
    // 4. ABA: evicted AND faulted back in during the read: the state looks the same but the version moved
    vm.optimistic_read(5);
    let r = vm.try_optimistic(5, || {
        pressure(&vm, 5, 200);
        vm.lock_exclusive(5);
        vm.unlock_exclusive(5);
        assert_eq!(state_of(vm.state[5].load(Ordering::SeqCst)), 0);
    });
    assert!(r.is_none(), "the version must catch evict + reload");
    // 5. a shared latch pins the page against any pressure; releasing it makes the page evictable again
    vm.lock_shared(5);
    vm.lock_shared(5);
    pressure(&vm, 5, 500);
    assert_eq!(state_of(vm.state[5].load(Ordering::SeqCst)), 2);
    assert_eq!(verify_page(5, &vm.copy_out(5)), 2);
    vm.unlock_shared(5);
    pressure(&vm, 5, 500);
    assert!(
        vm.resident_pages().contains(&5),
        "one reader left: still pinned"
    );
    vm.unlock_shared(5);
    pressure(&vm, 5, 500);
    assert!(!vm.resident_pages().contains(&5));
    assert_eq!(
        verify_page(5, &vm.optimistic_read(5)),
        2,
        "the update survived write-back and reload"
    );
    report.push("\nB: deterministic interleavings OK: write / eviction / evict+reload during an optimistic read are all rejected; shared latches pin".to_string());
    report
}

#[allow(clippy::needless_range_loop)] // `p` is the page id: it indexes the disk and the expected counts, and is checked
pub fn check_vmcache_stress() -> Vec<String> {
    let mut report = Vec::new();
    const PAGES: usize = 512;
    const CAPACITY: usize = 64;
    const THREADS: usize = 8;
    const OPS: usize = 40_000;
    report.push(format!(
        "B: stress, {THREADS} threads x {OPS} ops, {PAGES} pages, {CAPACITY} physical slots"
    ));
    for run in 1..=5u64 {
        let vm = VmCache::new(PAGES, CAPACITY);
        let expected: Vec<AtomicU64> = (0..PAGES).map(|_| AtomicU64::new(0)).collect();
        std::thread::scope(|s| {
            for t in 0..THREADS {
                let (vm, expected) = (&vm, &expected);
                s.spawn(move || {
                    let mut rng = Rng::new(run * 100 + t as u64);
                    // per-page counters only grow, so a thread must never see one go backwards (a stale reload would)
                    let mut seen = vec![0u64; PAGES];
                    for _ in 0..OPS {
                        let pid = if rng.pm(700) {
                            rng.below(24)
                        } else {
                            rng.below(PAGES as u64)
                        } as usize;
                        let c = match rng.below(100) {
                            0..=29 => {
                                vm.increment(pid);
                                expected[pid].fetch_add(1, Ordering::Relaxed);
                                continue;
                            }
                            30..=79 => verify_page(pid as u64, &vm.optimistic_read(pid)),
                            _ => {
                                vm.lock_shared(pid);
                                let a = vm.copy_out(pid);
                                if rng.pm(100) {
                                    std::thread::yield_now(); // hold the latch while others run the clock
                                }
                                let b = vm.copy_out(pid);
                                vm.unlock_shared(pid);
                                assert_eq!(a, b, "content changed under a shared latch");
                                verify_page(pid as u64, &a)
                            }
                        };
                        assert!(
                            c >= seen[pid],
                            "page {pid} went back in time: {c} < {}",
                            seen[pid]
                        );
                        seen[pid] = c;
                    }
                });
            }
        });
        vm.check_and_flush();
        let mut total = 0;
        for p in 0..PAGES {
            let c = verify_page(p as u64, &vm.disk[p].lock().unwrap());
            assert_eq!(
                c,
                expected[p].load(Ordering::SeqCst),
                "run {run}: lost or duplicated update on page {p}"
            );
            total += c;
        }
        let g = |a: &AtomicU64| a.load(Ordering::SeqCst);
        assert!(
            g(&vm.st.evictions) > 1000 && total > 0,
            "the stress must actually evict"
        );
        // thread-schedule dependent counters: informational only
        report.push(format!(
            "   run {run}: {total} updates intact; faults {} evictions {} write-backs {} optimistic ok {} retries {}",
            g(&vm.st.faults),
            g(&vm.st.evictions),
            g(&vm.st.writebacks),
            g(&vm.st.optimistic_ok),
            g(&vm.st.optimistic_retry)
        ));
    }
    report
}
