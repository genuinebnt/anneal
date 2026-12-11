use solution::*;

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn buffer() -> Vec<u8> {
    Vec::with_capacity(64)
}

fn clear(v: &mut Vec<u8>) {
    v.clear();
}

fn keep(_: &mut Vec<u8>) {}

static LIVE: AtomicUsize = AtomicUsize::new(0);

/// Counts how many of its kind are alive.
struct Counted;
impl Counted {
    fn new() -> Counted {
        LIVE.fetch_add(1, SeqCst);
        Counted
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, SeqCst);
    }
}

#[test]
fn reset_runs_on_return() {
    let p = Pool::new(buffer, clear);
    p.get().push(5);
    check!(r#"a buffer with data comes back cleared"#, p.get().len(), 0);
}

#[test]
fn a_pool_with_no_reset_keeps_the_data() {
    let p = Pool::new(buffer, keep);
    p.get().push(5);
    check!(r#"reset that does nothing"#, p.get().to_vec(), vec![5]);
}

#[test]
fn detach_keeps_the_object_out() {
    let p = Pool::new(buffer, clear);
    let mut g = p.get();
    g.push(1);
    let v = g.detach();
    let _next = p.get();
    check!(
        r#"detach, then get"#,
        (v.len(), p.idle(), p.created()),
        (1, 0, 2)
    );
}

#[test]
fn detach_does_not_reset() {
    let p = Pool::new(buffer, clear);
    let mut g = p.get();
    g.push(9);
    let v = g.detach();
    check!(r#"the detached object keeps its data"#, v, vec![9]);
}

#[test]
fn drop_order_does_not_matter() {
    let p = Pool::new(buffer, clear);
    let (a, b, c) = (p.get(), p.get(), p.get());
    drop(b);
    drop(c);
    drop(a);
    check!(
        r#"three guards dropped in any order"#,
        (p.idle(), p.created()),
        (3, 3)
    );
}

#[test]
fn guards_deref_mut() {
    let p = Pool::new(buffer, clear);
    let mut g = p.get();
    g.push(4);
    g.push(5);
    check!(r#"write through the guard"#, (g.len(), g[0]), (2, 4));
}

#[test]
fn a_panic_returns_the_object() {
    let p = Pool::new(buffer, clear);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _g = p.get();
        panic!("boom");
    }));
    assert!(r.is_err());
    check!(
        r#"a panic while a guard is alive"#,
        (p.idle(), p.created()),
        (1, 1)
    );
}

#[test]
fn dropping_the_pool_drops_the_idle_objects_once() {
    LIVE.store(0, SeqCst);
    {
        let p = Pool::new(Counted::new, |_| {});
        let (a, b, c) = (p.get(), p.get(), p.get());
        drop(a);
        drop(b);
        assert_eq!(LIVE.load(SeqCst), 3);
        drop(c);
    }
    check!("3 objects built, pool dropped", LIVE.load(SeqCst), 0);
}

#[test]
fn random_borrowing_matches_a_model() {
    let mut rng = anneal_prelude::Rng::new(9707);
    for _ in 0..200 {
        let pool = Pool::new(buffer, clear);
        let mut held = Vec::new();
        let (mut idle, mut created) = (0usize, 0usize);
        let mut log = Vec::new();
        for _ in 0..rng.int(0, 40) {
            if rng.bool() || held.is_empty() {
                held.push(pool.get());
                if idle > 0 {
                    idle -= 1;
                } else {
                    created += 1;
                }
                log.push("get");
            } else {
                let i = rng.below(held.len());
                drop(held.swap_remove(i));
                idle += 1;
                log.push("drop");
            }
            check!(
                log.join(", "),
                (pool.idle(), pool.created()),
                (idle, created)
            );
        }
    }
}
