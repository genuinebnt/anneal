use solution::*;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Probe(Arc<AtomicUsize>, u32);
impl Drop for Probe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn value_dropped_exactly_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    {
        let c = Once::new();
        c.get_or_init(|| Probe(drops.clone(), 1));
        c.get_or_init(|| Probe(drops.clone(), 2));
        check!(
            "two get_or_init calls, drop the cell",
            drops.load(Ordering::SeqCst),
            0
        );
    }
    check!("after the cell is dropped", drops.load(Ordering::SeqCst), 1);
}

#[test]
fn empty_cell_drops_nothing() {
    let drops = Arc::new(AtomicUsize::new(0));
    drop(Once::<Probe>::new());
    check!("an empty cell is dropped", drops.load(Ordering::SeqCst), 0);
}

#[test]
fn into_inner_moves_the_value_out_without_dropping_it() {
    let drops = Arc::new(AtomicUsize::new(0));
    let c = Once::new();
    c.get_or_init(|| Probe(drops.clone(), 7));
    let p = c.into_inner().unwrap();
    check!(
        "into_inner, value still alive",
        (drops.load(Ordering::SeqCst), p.1),
        (0, 7)
    );
    drop(p);
    check!(
        "after dropping the moved value",
        drops.load(Ordering::SeqCst),
        1
    );
}

#[test]
fn panic_leaves_it_empty() {
    check!(
        r#"initializer panics, then another succeeds"#,
        {
            let c = Once::new();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                c.get_or_init(|| -> u32 { panic!("boom") });
            }));
            (r.is_err(), c.get().copied(), *c.get_or_init(|| 9))
        },
        (true, None, 9)
    );
}

#[test]
fn panic_twice_then_ok() {
    check!(
        r#"two failed initializers, then success"#,
        {
            let c = Once::new();
            for _ in 0..2 {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    c.get_or_init(|| -> u8 { panic!("no") });
                }));
            }
            *c.get_or_init(|| 4)
        },
        4
    );
}

#[test]
fn initializer_not_run_when_full() {
    check!(
        r#"closure counts its calls"#,
        {
            let c = Once::new();
            let mut calls = 0;
            c.get_or_init(|| {
                calls += 1;
                1
            });
            c.get_or_init(|| {
                calls += 1;
                2
            });
            calls
        },
        1
    );
}

#[test]
fn borrowing_initializer() {
    check!(
        r#"FnOnce moves a captured String"#,
        {
            let s = String::from("moved");
            let c = Once::new();
            c.get_or_init(move || s).len()
        },
        5
    );
}

#[test]
fn sixteen_threads_one_initializer() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    let cell = Arc::new(Once::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(16));
    let hs: Vec<_> = (0..16usize)
        .map(|t| {
            let (cell, calls, barrier) = (cell.clone(), calls.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                let r = cell.get_or_init(|| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    vec![t; 1000]
                });
                // every thread must see the finished vector, never a half-written one
                (
                    r.len(),
                    r.iter().all(|&x| x == r[0]),
                    r as *const Vec<usize> as usize,
                )
            })
        })
        .collect();
    let results: Vec<_> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    let same_addr = results.iter().all(|r| r.2 == results[0].2);
    check!(
        "16 racing callers: initializer calls",
        calls.load(Ordering::SeqCst),
        1
    );
    check!(
        "all see len 1000 and one address",
        (results.iter().all(|r| r.0 == 1000 && r.1), same_addr),
        (true, true)
    );
}

#[test]
fn many_cells_many_rounds() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    for _ in 0..200 {
        let cell = Arc::new(Once::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let (cell, calls) = (cell.clone(), calls.clone());
                std::thread::spawn(move || {
                    *cell.get_or_init(|| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        42u64
                    })
                })
            })
            .collect();
        let vals: Vec<u64> = hs.into_iter().map(|h| h.join().unwrap()).collect();
        check!(
            "4 threads racing on a fresh cell",
            (vals, calls.load(Ordering::SeqCst)),
            (vec![42; 4], 1)
        );
    }
}

#[test]
fn is_sync_and_send_for_the_right_types() {
    fn needs_sync<T: Sync>() {}
    fn needs_send<T: Send>() {}
    needs_sync::<Once<String>>();
    needs_send::<Once<String>>();
    needs_sync::<Once<Vec<u8>>>();
}

/// `Is::<T>::SYNC` / `Is::<T>::SEND` are `true` only when `T` has the trait: the inherent const wins when its bound
/// holds, the trait's default otherwise. That lets a test check that a type is *not* `Sync` or `Send`.
#[allow(dead_code)]
struct Is<T: ?Sized>(std::marker::PhantomData<T>);
trait Fallback {
    const SYNC: bool = false;
    const SEND: bool = false;
}
impl<T: ?Sized> Fallback for Is<T> {}
#[allow(dead_code)]
impl<T: ?Sized + Sync> Is<T> {
    const SYNC: bool = true;
}
#[allow(dead_code)]
impl<T: ?Sized + Send> Is<T> {
    const SEND: bool = true;
}

#[test]
fn not_sync_or_send_for_the_wrong_types() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::MutexGuard;
    // Cell is Send but not Sync: two threads would share the same `&Cell`. MutexGuard is Sync but not Send: the
    // thread that wins the race stores a value that other threads then read (and the last owner drops).
    check!(
        "(Once<Cell<u32>>: Sync, Once<MutexGuard<u8>>: Sync, Once<Rc<u8>>: Send, Once<Cell<u32>>: Send)",
        (Is::<Once<Cell<u32>>>::SYNC, Is::<Once<MutexGuard<'static, u8>>>::SYNC, Is::<Once<Rc<u8>>>::SEND, Is::<Once<Cell<u32>>>::SEND),
        (false, false, false, true)
    );
}

#[test]
fn miri_value_reaches_a_reader_on_another_thread() {
    // The reader only touches the value after `get` returned Some: the READY flag has to publish the write.
    let c = std::sync::Arc::new(Once::new());
    let writer = {
        let c = c.clone();
        std::thread::spawn(move || {
            c.get_or_init(|| vec![1u32, 2, 3]);
        })
    };
    let seen = loop {
        if let Some(v) = c.get() {
            break v.iter().sum::<u32>();
        }
        std::thread::yield_now();
    };
    writer.join().unwrap();
    check!("sum of the Vec another thread stored", seen, 6);
}

#[test]
fn miri_into_inner_and_drop_free_everything() {
    // Under Miri a double drop is undefined behaviour and a value never dropped is a leak.
    let taken = Once::new();
    taken.get_or_init(|| String::from("moved out"));
    let kept = Once::new();
    kept.get_or_init(|| vec![String::from("dropped with the cell")]);
    check!(
        "into_inner, then drop a full cell",
        taken.into_inner(),
        Some(String::from("moved out"))
    );
    drop(kept);
}
