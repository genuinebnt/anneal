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
fn zero_sized_value() {
    let l = SeqLock::new(());
    l.write(());
    check!(r#"SeqLock<()>"#, l.read(), ());
}

#[test]
fn a_large_value() {
    let l = SeqLock::new([0u8; 1000]);
    l.write([2; 1000]);
    check!(r#"a [u8; 1000] array"#, l.read() == [2u8; 1000], true);
}

#[test]
fn reads_do_not_change_the_value() {
    let l = SeqLock::new([6u64; 8]);
    check!(r#"read twice"#, (l.read(), l.read()), ([6; 8], [6; 8]));
}

#[test]
fn the_lock_is_shareable() {
    fn is_sync<T: Sync + Send>() -> bool {
        true
    }
    let ok = is_sync::<SeqLock<[u64; 8]>>();
    check!(r#"SeqLock<[u64; 8]> is Sync and Send"#, ok, true);
}

#[test]
fn readers_see_every_write_in_order() {
    let l = SeqLock::new([0u64; 8]);
    let bad = hammer(|v| l.write(v), || l.read(), 1, 500_000, 0);
    check!("one reader, 500k reads: torn or backwards reads", bad, 0);
}

#[test]
fn many_readers_no_torn_reads() {
    let l = SeqLock::new([0u64; 8]);
    let bad = hammer(|v| l.write(v), || l.read(), 6, 150_000, 0);
    check!("6 readers x 150k reads: torn or backwards reads", bad, 0);
}

#[test]
fn the_value_is_final_after_the_writer_stops() {
    let l = SeqLock::new([0u64; 8]);
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 1..=100_000u64 {
                l.write([i; 8]);
            }
        });
    });
    check!("after 100k writes", l.read(), [100_000u64; 8]);
}

#[test]
fn random_writes_read_back_the_last_one() {
    let mut rng = anneal_prelude::Rng::new(8606);
    for _ in 0..100 {
        let lock = SeqLock::new((0u32, 0u64));
        let mut last = (0, 0);
        for _ in 0..rng.int(0, 20) {
            last = (rng.int(0, 1000) as u32, rng.int(0, 1_000_000) as u64);
            lock.write(last);
            check!(format!("after write {last:?}"), lock.read(), last);
        }
    }
}

#[test]
fn three_readers_beat_a_mutex() {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if cores < 4 {
        println!("skipped: fewer than four cores");
        return;
    }
    let locked = Locked(Mutex::new([1; 8]));
    let yours = SeqLock::new([1u64; 8]);
    anneal_prelude::assert_faster(
        "3 readers x 400k reads against a writer",
        2.0,
        5,
        || {
            hammer(
                |v| *locked.0.lock().unwrap() = v,
                || *locked.0.lock().unwrap(),
                3,
                400_000,
                300,
            )
        },
        || hammer(|v| yours.write(v), || yours.read(), 3, 400_000, 300),
    );
}
