use solution::*;

#[allow(dead_code)]
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Runs `work` on `threads` threads at once and waits for all of them.
#[allow(dead_code)]
fn hammer(threads: usize, work: impl Fn() + Sync) {
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(&work);
        }
    });
}

use std::mem::{align_of, size_of};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The layout of the starter, kept here so the test can time against it.
#[allow(dead_code)]
struct Bare(AtomicU64);

#[test]
fn the_size_is_a_multiple_of_the_alignment() {
    check!(
        r#"size_of::<Slot>() % align_of::<Slot>()"#,
        size_of::<Slot>() % align_of::<Slot>(),
        0
    );
}

#[test]
fn alignment_is_a_power_of_two_at_least_64() {
    check!(
        r#"align_of::<Slot>()"#,
        align_of::<Slot>().is_power_of_two() && align_of::<Slot>() >= 64,
        true
    );
}

#[test]
fn no_two_slots_share_a_line() {
    let s = Slots::new(16);
    check!(
        r#"slot i and i+1 for 16 slots"#,
        (0..15).all(|i| s.address(i) / 64 != s.address(i + 1) / 64),
        true
    );
}

#[test]
fn the_counter_is_still_eight_bytes_of_state() {
    let s = Slots::new(2);
    s.bump(1, 11);
    check!(
        r#"the AtomicU64 field is public and readable"#,
        s.total(),
        11
    );
}

#[test]
fn empty_pool() {
    check!(r#"Slots::new(0).total()"#, Slots::new(0).total(), 0);
}

#[test]
fn zero_bumps() {
    let s = Slots::new(1);
    s.bump(0, 0);
    check!(r#"bump(0, 0)"#, s.total(), 0);
}

#[test]
fn one_worker() {
    let s = Slots::new(1);
    s.bump(0, 5);
    check!(r#"Slots::new(1), bump 5"#, s.total(), 5);
}

#[test]
#[should_panic]
fn a_missing_worker_panics() {
    Slots::new(2).bump(2, 1);
}

#[test]
fn random_worker_counts_and_bumps_add_up() {
    let mut rng = anneal_prelude::Rng::new(8202);
    for _ in 0..40 {
        let workers = rng.int(1, 9) as usize;
        let bumps: Vec<u64> = (0..workers).map(|_| rng.int(0, 3000) as u64).collect();
        let s = Slots::new(workers);
        std::thread::scope(|sc| {
            for (i, &n) in bumps.iter().enumerate() {
                let s = &s;
                sc.spawn(move || s.bump(i, n));
            }
        });
        check!(
            format!("{workers} workers bumping {bumps:?}"),
            s.total(),
            bumps.iter().sum::<u64>()
        );
    }
}
