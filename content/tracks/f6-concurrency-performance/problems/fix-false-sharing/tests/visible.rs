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
fn a_slot_fills_a_cache_line() {
    check!(
        r#"size_of::<Slot>(), align_of::<Slot>()"#,
        (size_of::<Slot>() >= 64, align_of::<Slot>() >= 64),
        (true, true)
    );
}

#[test]
fn consecutive_slots_are_a_line_apart() {
    let s = Slots::new(4);
    check!(
        r#"address(1) - address(0)"#,
        s.address(1) - s.address(0) >= 64,
        true
    );
}

#[test]
fn slots_start_on_line_boundaries() {
    let s = Slots::new(4);
    check!(
        r#"address(0) % 64"#,
        (0..4).all(|i| s.address(i) % 64 == 0),
        true
    );
}

#[test]
fn bumps_add_up() {
    let s = Slots::new(2);
    s.bump(0, 3);
    s.bump(1, 4);
    check!(r#"worker 0 bumps 3, worker 1 bumps 4"#, s.total(), 7);
}

#[test]
fn workers_in_parallel() {
    let s = Slots::new(8);
    std::thread::scope(|sc| {
        for i in 0..8 {
            let s = &s;
            sc.spawn(move || s.bump(i, 10_000));
        }
    });
    check!(r#"8 workers, 10000 bumps each"#, s.total(), 80_000);
}

#[test]
fn four_padded_workers_beat_four_bare_ones() {
    if cores() < 4 || !cfg!(target_arch = "x86_64") {
        println!("skipped: needs four cores and x86-64's 64-byte lines");
        return;
    }
    let bare: Vec<Bare> = (0..4).map(|_| Bare(AtomicU64::new(0))).collect();
    let yours = Slots::new(4);
    anneal_prelude::assert_faster(
        "4 workers x 2M bumps",
        3.0,
        5,
        || {
            std::thread::scope(|s| {
                for slot in &bare {
                    s.spawn(move || {
                        (0..2_000_000).for_each(|_| {
                            slot.0.fetch_add(1, Relaxed);
                        })
                    });
                }
            })
        },
        || {
            std::thread::scope(|s| {
                for i in 0..4 {
                    let yours = &yours;
                    s.spawn(move || yours.bump(i, 2_000_000));
                }
            })
        },
    );
}
