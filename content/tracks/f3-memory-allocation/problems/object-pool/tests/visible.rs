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
fn a_new_pool_is_empty() {
    let p = Pool::new(buffer, clear);
    check!(r#"Pool::new"#, (p.idle(), p.created()), (0, 0));
}

#[test]
fn get_builds_one() {
    let p = Pool::new(buffer, clear);
    let g = p.get();
    check!(
        r#"one get"#,
        (p.created(), p.idle(), g.capacity()),
        (1, 0, 64)
    );
}

#[test]
fn dropping_returns_the_object() {
    let p = Pool::new(buffer, clear);
    drop(p.get());
    check!(r#"get, drop"#, (p.created(), p.idle()), (1, 1));
}

#[test]
fn the_object_is_reused() {
    let p = Pool::new(buffer, clear);
    for _ in 0..100 {
        drop(p.get());
    }
    check!(
        r#"100 get-and-drop cycles"#,
        (p.created(), p.idle()),
        (1, 1)
    );
}

#[test]
fn returned_buffers_come_back_empty_with_their_capacity() {
    let p = Pool::new(buffer, clear);
    {
        let mut g = p.get();
        g.extend_from_slice(&[7; 1000]);
    }
    let g = p.get();
    check!(
        r#"write 1000 bytes, drop, get again"#,
        (g.len(), g.capacity() >= 1000, p.created()),
        (0, true, 1)
    );
}

#[test]
fn guards_alive_together_are_distinct_objects() {
    let p = Pool::new(buffer, clear);
    let (_a, _b, _c) = (p.get(), p.get(), p.get());
    check!(r#"three guards at once"#, (p.created(), p.idle()), (3, 0));
}

#[test]
fn after_a_warm_up_nothing_allocates() {
    let p = Pool::new(buffer, clear);
    drop((p.get(), p.get(), p.get(), p.get()));
    let (_, n) = anneal_prelude::allocs(|| {
        for _ in 0..1000 {
            let (mut a, mut b) = (p.get(), p.get());
            a.extend_from_slice(&[1; 32]);
            b.extend_from_slice(&[2; 32]);
        }
    });
    check!(
        "1000 rounds of two buffers after warming up four",
        (n.count, p.created()),
        (0, 4)
    );
}
