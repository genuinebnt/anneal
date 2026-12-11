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
fn one_shard_is_a_plain_counter() {
    let c = Counter::new(1);
    hammer(4, || {
        for _ in 0..50_000 {
            c.add(1);
        }
    });
    check!(
        r#"Counter::new(1), 4 threads of 50000 adds"#,
        c.get(),
        200_000
    );
}

#[test]
fn big_shard_count() {
    let c = Counter::new(1000);
    hammer(4, || {
        for _ in 0..10_000 {
            c.add(1);
        }
    });
    check!(r#"Counter::new(1000), 4 threads"#, c.get(), 40_000);
}

#[test]
fn large_increments() {
    let c = Counter::new(4);
    for _ in 0..3 {
        c.add(u32::MAX as u64);
    }
    check!(r#"add u32::MAX three times"#, c.get(), 3 * u32::MAX as u64);
}

#[test]
fn reads_while_writers_run_never_exceed_the_final_total() {
    let c = Counter::new(8);
    let mut ok = true;
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..100_000 {
                    c.add(1);
                }
            });
        }
        let mut last = 0;
        for _ in 0..200 {
            let now = c.get();
            ok &= now >= last && now <= 400_000;
            last = now;
        }
    });
    check!(
        r#"a reader polls while 4 threads add"#,
        (ok, c.get()),
        (true, 400_000)
    );
}

#[test]
fn the_counter_can_be_shared() {
    fn assert_sync<T: Sync + Send>() {}
    assert_sync::<Counter>();
}

#[test]
fn a_shared_counter_across_scopes() {
    let c = Counter::new(8);
    for _ in 0..2 {
        hammer(4, || {
            for _ in 0..5000 {
                c.add(1);
            }
        });
    }
    check!(
        r#"the same counter used by two rounds of threads"#,
        c.get(),
        2 * 4 * 5000
    );
}

#[test]
fn two_counters_are_independent() {
    let (a, b) = (Counter::new(4), Counter::new(4));
    a.add(10);
    b.add(3);
    check!(r#"adds to a do not show in b"#, (a.get(), b.get()), (10, 3));
}

#[test]
fn a_single_thread_sees_its_own_adds() {
    let c = Counter::new(8);
    for _ in 0..1000 {
        c.add(2);
    }
    check!(
        r#"1000 adds of 2 from one thread over 8 shards"#,
        c.get(),
        2000
    );
}

#[test]
fn random_shard_and_thread_counts_add_up() {
    let mut rng = anneal_prelude::Rng::new(8101);
    for _ in 0..40 {
        let shards = rng.int(0, 12) as usize;
        let threads = rng.int(1, 6) as usize;
        let per_thread = rng.int(0, 2000) as u64;
        let step = rng.int(0, 5) as u64;
        let c = Counter::new(shards);
        hammer(threads, || {
            for _ in 0..per_thread {
                c.add(step);
            }
        });
        check!(
            format!("{shards} shards, {threads} threads, {per_thread} adds of {step}"),
            c.get(),
            threads as u64 * per_thread * step
        );
    }
}

#[test]
fn eight_threads_on_sixteen_shards_beat_one_atomic_by_more_than_two() {
    if cores() < 4 {
        println!("skipped: fewer than four cores");
        return;
    }
    let (naive, yours) = (Naive(AtomicU64::new(0)), Counter::new(16));
    anneal_prelude::assert_faster(
        "8 threads x 500k adds",
        2.0,
        5,
        || hammer(8, || (0..500_000).for_each(|_| naive.add(1))),
        || hammer(8, || (0..500_000).for_each(|_| yours.add(1))),
    );
}
