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

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What the starter does: every thread adds to one atomic.
#[allow(dead_code)]
struct Naive(AtomicU64);

impl Naive {
    #[allow(dead_code)]
    fn add(&self, n: u64) {
        self.0.fetch_add(n, Relaxed);
    }
}

#[test]
fn a_new_counter_reads_zero() {
    check!(r#"Counter::new(4).get()"#, Counter::new(4).get(), 0);
}

#[test]
fn adds_accumulate() {
    let c = Counter::new(4);
    c.add(5);
    c.add(7);
    c.add(0);
    check!(r#"add 5, add 7, add 0"#, c.get(), 12);
}

#[test]
fn zero_shards_still_works() {
    let c = Counter::new(0);
    c.add(9);
    check!(r#"Counter::new(0), add 9"#, c.get(), 9);
}

#[test]
fn many_threads_add_up() {
    let c = Counter::new(16);
    hammer(8, || {
        for _ in 0..100_000 {
            c.add(1);
        }
    });
    check!(
        r#"8 threads, 100000 adds of 1, 16 shards"#,
        c.get(),
        800_000
    );
}

#[test]
fn more_threads_than_shards() {
    let c = Counter::new(2);
    hammer(6, || {
        for _ in 0..10_000 {
            c.add(3);
        }
    });
    check!(r#"6 threads, 2 shards"#, c.get(), 6 * 10_000 * 3);
}

#[test]
fn four_threads_beat_one_atomic() {
    if cores() < 2 {
        println!("skipped: one core, so there is nothing to contend for");
        return;
    }
    let (naive, yours) = (Naive(AtomicU64::new(0)), Counter::new(16));
    anneal_prelude::assert_faster(
        "4 threads x 1M adds",
        2.5,
        5,
        || hammer(4, || (0..1_000_000).for_each(|_| naive.add(1))),
        || hammer(4, || (0..1_000_000).for_each(|_| yours.add(1))),
    );
    check!("the adds were all counted", yours.get() % 4_000_000, 0);
}
