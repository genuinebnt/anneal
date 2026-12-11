use solution::*;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

type Block = [u64; 8];

/// What the starter does: a mutex around the value.
#[allow(dead_code)]
struct Locked(Mutex<Block>);

/// Runs a writer that stores `[i; 8]` for i = 1, 2, ... until the readers finish, and `readers` threads that each call
/// `read` `n` times. Returns how many reads were torn (not all eight words equal) or went backwards.
#[allow(dead_code)]
fn hammer<R: Fn() -> Block + Sync>(
    write: impl Fn(Block) + Sync,
    read: R,
    readers: usize,
    n: usize,
    gap: usize,
) -> usize {
    let stop = AtomicBool::new(false);
    let bad = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut i = 1u64;
            while !stop.load(Relaxed) {
                write([i; 8]);
                i += 1;
                for _ in 0..gap {
                    std::hint::spin_loop();
                }
            }
        });
        let hs: Vec<_> = (0..readers)
            .map(|_| {
                s.spawn(|| {
                    let mut last = 0;
                    for _ in 0..n {
                        let v = read();
                        if v.iter().any(|&x| x != v[0]) || v[0] < last {
                            bad.fetch_add(1, Relaxed);
                        }
                        last = v[0];
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        stop.store(true, Relaxed);
    });
    bad.load(Relaxed)
}

#[test]
fn starts_with_the_initial_value() {
    check!(
        r#"SeqLock::new([3; 8]).read()"#,
        SeqLock::new([3u64; 8]).read(),
        [3; 8]
    );
}

#[test]
fn write_then_read() {
    let l = SeqLock::new([0u64; 8]);
    l.write([9; 8]);
    check!(r#"write [9; 8], read"#, l.read(), [9; 8]);
}

#[test]
fn the_last_write_wins() {
    let l = SeqLock::new([0u64; 8]);
    for i in 1..=3 {
        l.write([i; 8]);
    }
    check!(r#"writes 1, 2, 3"#, l.read(), [3; 8]);
}

#[test]
fn other_types_work() {
    let l = SeqLock::new((0u8, 0.0f32));
    l.write((7, 1.5));
    check!(r#"a (u8, f32) pair"#, l.read(), (7, 1.5));
}

#[test]
fn many_reads_are_stable() {
    let l = SeqLock::new([4u64; 8]);
    check!(
        r#"10,000 reads with no writer"#,
        (0..10_000).all(|_| l.read() == [4; 8]),
        true
    );
}

#[test]
fn no_torn_reads_under_a_hot_writer() {
    let l = SeqLock::new([1u64; 8]);
    let bad = hammer(|v| l.write(v), || l.read(), 3, 300_000, 0);
    check!(
        "3 readers x 300k reads against a writer that never stops: torn or backwards reads",
        bad,
        0
    );
}
