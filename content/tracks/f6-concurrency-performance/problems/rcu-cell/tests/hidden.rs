use solution::*;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Runs `update` on another thread and returns the slowest `read` this thread saw while it ran.
#[allow(dead_code)]
fn slowest_read(read: impl Fn(), update: impl FnOnce() + Send) -> Duration {
    let done = AtomicBool::new(false);
    let mut worst = Duration::ZERO;
    std::thread::scope(|s| {
        s.spawn(|| {
            update();
            done.store(true, SeqCst);
        });
        while !done.load(SeqCst) {
            let t = Instant::now();
            read();
            worst = worst.max(t.elapsed());
        }
    });
    worst
}

/// A value that counts how many of its kind are alive.
#[allow(dead_code)]
struct D {
    id: u32,
    live: Arc<AtomicUsize>,
}

#[allow(dead_code)]
fn counted(live: &Arc<AtomicUsize>, id: u32) -> D {
    live.fetch_add(1, SeqCst);
    D {
        id,
        live: live.clone(),
    }
}

impl Drop for D {
    fn drop(&mut self) {
        self.live.fetch_sub(1, SeqCst);
    }
}

#[test]
fn a_unit_value() {
    let r = Rcu::new(());
    r.update(|_| ());
    check!(r#"Rcu<()>"#, *r.read(), ());
}

#[test]
fn f_runs_once_per_update() {
    let r = Rcu::new(0u32);
    let mut calls = 0;
    for _ in 0..10 {
        r.update(|v| {
            calls += 1;
            v + 1
        });
    }
    check!(r#"10 updates, count the calls to f"#, calls, 10);
}

#[test]
fn f_may_return_a_value_built_from_a_borrow() {
    let r = Rcu::new(String::from("hello"));
    r.update(|s| s.to_uppercase());
    check!(
        r#"update(|s| s.to_uppercase())"#,
        r.read().as_str().to_string(),
        "HELLO".to_string()
    );
}

#[test]
fn the_cell_is_shareable() {
    fn both<T: Sync + Send>() -> bool {
        true
    }
    let ok = both::<Rcu<u64>>();
    check!(r#"Rcu<u64> is Sync and Send"#, ok, true);
}

#[test]
fn an_old_version_lives_until_its_last_reader_lets_go() {
    let live = Arc::new(AtomicUsize::new(0));
    let r = Rcu::new(counted(&live, 0));
    check!("one version alive", live.load(SeqCst), 1);
    let held = r.read();
    r.update(|d| counted(&live, d.id + 1));
    check!(
        "a reader still holds version 0, version 1 is current",
        live.load(SeqCst),
        2
    );
    check!("the held snapshot is still version 0", held.id, 0);
    check!("the current version is 1", r.read().id, 1);
    drop(held);
    check!("the last reader of version 0 is gone", live.load(SeqCst), 1);
    drop(r);
    check!("the cell is dropped", live.load(SeqCst), 0);
}

#[test]
fn a_panicking_update_changes_nothing_and_blocks_nobody() {
    let r = Rcu::new(5i32);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        r.update(|_| -> i32 { panic!("boom") })
    }));
    check!(
        "the panic reaches the caller, the value is as it was",
        (result.is_err(), *r.read()),
        (true, 5)
    );
    r.update(|v| v + 1);
    check!("a later update works", *r.read(), 6);
    std::thread::scope(|s| {
        s.spawn(|| r.update(|v| v + 1));
    });
    check!("and one from another thread", *r.read(), 7);
}

#[test]
fn concurrent_updates_lose_nothing() {
    let r = Rcu::new(0u64);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..3_000 {
                    r.update(|v| {
                        std::thread::yield_now();
                        v + 1
                    });
                }
            });
        }
    });
    check!("8 threads x 3,000 increments", *r.read(), 24_000);
}

#[test]
fn readers_see_whole_versions_in_order() {
    // Version n is a vector of n copies of n, so a torn or reused version is easy to spot.
    let r = Rcu::new(Vec::<u64>::new());
    let stop = AtomicBool::new(false);
    let bad = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let readers: Vec<_> = (0..3)
            .map(|_| {
                s.spawn(|| {
                    let mut last = 0;
                    while !stop.load(SeqCst) {
                        let v = r.read();
                        let n = v.len() as u64;
                        if n < last || v.iter().any(|&x| x != n) {
                            bad.fetch_add(1, SeqCst);
                        }
                        last = n;
                    }
                })
            })
            .collect();
        std::thread::scope(|w| {
            for _ in 0..2 {
                w.spawn(|| {
                    for _ in 0..1_000 {
                        r.update(|v| vec![v.len() as u64 + 1; v.len() + 1]);
                    }
                });
            }
        });
        stop.store(true, SeqCst);
        for h in readers {
            h.join().unwrap();
        }
    });
    check!(
        "reads that were torn, reused or went backwards",
        bad.load(SeqCst),
        0
    );
    check!("versions after 2 x 1,000 updates", r.read().len(), 2_000);
}

#[test]
fn a_reader_does_not_wait_for_a_slow_drop() {
    // Version 0 sleeps in its destructor. The update that replaces it must not keep readers waiting for that.
    struct Slow(u32);
    impl Drop for Slow {
        fn drop(&mut self) {
            if self.0 == 0 {
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
    let r = Rcu::new(Slow(0));
    let worst = slowest_read(
        || {
            std::hint::black_box(r.read().0);
        },
        || r.update(|_| Slow(1)),
    );
    check!(
        "slowest read while version 0 was being dropped was under 150 ms",
        worst < Duration::from_millis(150),
        true
    );
    check!("the new version is current", r.read().0, 1);
}

#[test]
fn many_readers_during_a_slow_update() {
    let r = Rcu::new(0u32);
    let worst = std::sync::Mutex::new(Duration::ZERO);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                let start = Instant::now();
                let mut slowest = Duration::ZERO;
                while start.elapsed() < Duration::from_millis(400) {
                    let t = Instant::now();
                    std::hint::black_box(*r.read());
                    slowest = slowest.max(t.elapsed());
                }
                let mut w = worst.lock().unwrap();
                *w = (*w).max(slowest);
            });
        }
        std::thread::sleep(Duration::from_millis(50));
        r.update(|v| {
            std::thread::sleep(Duration::from_millis(250));
            v + 1
        });
    });
    check!(
        "slowest read among 3 readers during a 250 ms update was under 150 ms",
        *worst.lock().unwrap() < Duration::from_millis(150),
        true
    );
}

#[test]
fn random_updates_and_snapshots_match_a_model() {
    let mut rng = anneal_prelude::Rng::new(6107);
    for _ in 0..300 {
        let r = Rcu::new(vec![0u32]);
        let mut model = vec![0u32];
        let mut saved: Vec<(Arc<Vec<u32>>, Vec<u32>)> = Vec::new();
        let ops = rng.below(40) + 1;
        for _ in 0..ops {
            match rng.below(3) {
                0 => saved.push((r.read(), model.clone())),
                1 => {
                    let x = rng.below(1000) as u32;
                    r.update(|v| {
                        let mut next = v.clone();
                        next.push(x);
                        next
                    });
                    model.push(x);
                }
                _ => {
                    check!(
                        format!("the current value after {:?}", model),
                        (*r.read()).clone(),
                        model.clone()
                    );
                }
            }
            for (snapshot, want) in &saved {
                check!(
                    format!("a snapshot taken earlier, model now {:?}", model),
                    (**snapshot).clone(),
                    want.clone()
                );
            }
        }
    }
}
