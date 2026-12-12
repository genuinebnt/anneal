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
fn reads_the_initial_value() {
    check!(r#"Rcu::new(5).read()"#, *Rcu::new(5).read(), 5);
}

#[test]
fn update_replaces_the_value() {
    let r = Rcu::new(1);
    r.update(|v| v + 1);
    check!(r#"update(|v| v + 1) on 1"#, *r.read(), 2);
}

#[test]
fn a_snapshot_is_not_changed_by_an_update() {
    let r = Rcu::new(1);
    let old = r.read();
    r.update(|v| v + 10);
    check!(
        r#"snapshot of 1, then update(|v| v + 10)"#,
        (*old, *r.read()),
        (1, 11)
    );
}

#[test]
fn reads_without_an_update_share_one_allocation() {
    let r = Rcu::new(String::from("x"));
    check!(
        r#"two reads in a row"#,
        Arc::ptr_eq(&r.read(), &r.read()),
        true
    );
}

#[test]
fn each_update_sees_the_one_before() {
    let r = Rcu::new(String::new());
    for c in ['a', 'b', 'c'] {
        r.update(|s| format!("{s}{c}"));
    }
    check!(
        r#"append 'a', 'b', 'c'"#,
        r.read().as_str().to_string(),
        "abc".to_string()
    );
}

#[test]
fn a_vector_grows_and_old_snapshots_keep_their_length() {
    let r = Rcu::new(Vec::<u32>::new());
    let old = r.read();
    r.update(|v| [v.as_slice(), &[1]].concat());
    let mid = r.read();
    r.update(|v| [v.as_slice(), &[2]].concat());
    check!(
        r#"snapshot of [], push 1, push 2"#,
        (old.len(), mid.len(), r.read().len()),
        (0, 1, 2)
    );
}

#[test]
fn a_reader_does_not_wait_for_a_slow_update() {
    let r = Rcu::new(1u32);
    let worst = slowest_read(
        || {
            assert!(*r.read() >= 1);
        },
        || {
            r.update(|v| {
                std::thread::sleep(Duration::from_millis(300));
                v + 1
            })
        },
    );
    check!(
        "slowest read during a 300 ms update was under 150 ms",
        worst < Duration::from_millis(150),
        true
    );
    check!("the update still landed", *r.read(), 2);
}
