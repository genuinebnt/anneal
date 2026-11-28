use solution::*;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Probe(Arc<AtomicUsize>);
impl Drop for Probe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn value_dropped_once_when_last_handle_goes() {
    let n = Arc::new(AtomicUsize::new(0));
    let a = MiniArc::new(Probe(n.clone()));
    let b = a.clone();
    let c = b.clone();
    drop(a);
    drop(c);
    check!("two of three handles dropped", n.load(Ordering::SeqCst), 0);
    drop(b);
    check!("last handle dropped", n.load(Ordering::SeqCst), 1);
}

#[test]
fn try_unwrap_moves_value_without_dropping_it() {
    let n = Arc::new(AtomicUsize::new(0));
    let a = MiniArc::new(Probe(n.clone()));
    let p = MiniArc::try_unwrap(a).ok().unwrap();
    check!("after try_unwrap, value alive", n.load(Ordering::SeqCst), 0);
    drop(p);
    check!(
        "after dropping the moved value",
        n.load(Ordering::SeqCst),
        1
    );
}

#[test]
fn failed_try_unwrap_keeps_everything_alive() {
    let n = Arc::new(AtomicUsize::new(0));
    let a = MiniArc::new(Probe(n.clone()));
    let b = a.clone();
    let back = MiniArc::try_unwrap(a).err().unwrap();
    check!(
        "shared try_unwrap fails: count, drops",
        (MiniArc::strong_count(&back), n.load(Ordering::SeqCst)),
        (2, 0)
    );
    drop(back);
    drop(b);
    check!("both handles dropped", n.load(Ordering::SeqCst), 1);
}

#[test]
fn sixteen_threads_clone_and_drop() {
    let n = Arc::new(AtomicUsize::new(0));
    let a = MiniArc::new(Probe(n.clone()));
    let hs: Vec<_> = (0..16)
        .map(|_| {
            let a = a.clone();
            std::thread::spawn(move || {
                for _ in 0..5_000 {
                    let b = a.clone();
                    let c = b.clone();
                    drop(b);
                    drop(c);
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    check!(
        "after the threads finish: count, drops",
        (MiniArc::strong_count(&a), n.load(Ordering::SeqCst)),
        (1, 0)
    );
    drop(a);
    check!("after the last drop", n.load(Ordering::SeqCst), 1);
}

#[test]
fn last_dropper_frees_exactly_once_under_a_race() {
    for _ in 0..300 {
        let n = Arc::new(AtomicUsize::new(0));
        let a = MiniArc::new(Probe(n.clone()));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let a = a.clone();
                std::thread::spawn(move || drop(a))
            })
            .collect();
        drop(a);
        for h in hs {
            h.join().unwrap();
        }
        check!(
            "five handles dropped on five threads",
            n.load(Ordering::SeqCst),
            1
        );
    }
}

#[test]
fn data_written_before_clone_is_visible() {
    check!(
        r#"a thread reads a Vec built before the spawn"#,
        {
            let a = MiniArc::new((0..1000u32).collect::<Vec<_>>());
            let b = a.clone();
            std::thread::spawn(move || b.iter().sum::<u32>())
                .join()
                .unwrap()
        },
        499_500
    );
}

#[test]
fn make_mut_unique_does_not_copy() {
    check!(
        r#"unique owner keeps its allocation"#,
        {
            let mut a = MiniArc::new(vec![1]);
            let before = &*a as *const Vec<i32>;
            MiniArc::make_mut(&mut a).push(2);
            let same = before == &*a as *const Vec<i32>;
            (same, (*a).clone())
        },
        (true, vec![1, 2])
    );
}

#[test]
fn make_mut_shared_copies() {
    check!(
        r#"shared owner detaches; the other copy is unchanged"#,
        {
            let mut a = MiniArc::new(vec![1]);
            let b = a.clone();
            MiniArc::make_mut(&mut a).push(2);
            (
                MiniArc::ptr_eq(&a, &b),
                (*a).clone(),
                (*b).clone(),
                MiniArc::strong_count(&b),
            )
        },
        (false, vec![1, 2], vec![1], 1)
    );
}

#[test]
fn zero_sized_values() {
    check!(
        r#"MiniArc<()> counts correctly"#,
        {
            let a = MiniArc::new(());
            let b = a.clone();
            let n = MiniArc::strong_count(&a);
            drop(b);
            (n, MiniArc::strong_count(&a))
        },
        (2, 1)
    );
}

#[test]
fn send_and_sync_for_sendable_data() {
    check!(
        r#"compile-time bounds"#,
        {
            fn s<T: Send + Sync>() {}
            s::<MiniArc<String>>();
            s::<MiniArc<Vec<u8>>>();
            true
        },
        true
    );
}

#[test]
fn random_clone_drop_matches_a_model() {
    let mut rng = anneal_prelude::Rng::new(4202);
    for _ in 0..200 {
        let first = MiniArc::new(0u8);
        let mut handles = vec![first];
        for _ in 0..rng.below(40) {
            if handles.len() == 1 || rng.below(3) != 0 {
                let i = rng.below(handles.len());
                let c = handles[i].clone();
                handles.push(c);
            } else {
                let i = rng.below(handles.len());
                handles.swap_remove(i);
            }
            check!(
                format!("{} live handles", handles.len()),
                MiniArc::strong_count(&handles[0]),
                handles.len()
            );
        }
    }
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
    use std::sync::MutexGuard;
    // Two clones on two threads share `&T` (needs Sync), and whichever drops last drops `T` there (needs Send).
    check!(
        "(MiniArc<Cell<u32>>: Send, MiniArc<Cell<u32>>: Sync, MiniArc<MutexGuard<u8>>: Send, MiniArc<MutexGuard<u8>>: Sync)",
        (
            Is::<MiniArc<Cell<u32>>>::SEND,
            Is::<MiniArc<Cell<u32>>>::SYNC,
            Is::<MiniArc<MutexGuard<'static, u8>>>::SEND,
            Is::<MiniArc<MutexGuard<'static, u8>>>::SYNC,
        ),
        (false, false, false, false)
    );
}

#[test]
fn miri_try_unwrap_after_another_thread_lets_go() {
    // try_unwrap succeeds once the other thread dropped its clone; the moved-out Vec must be the one it read.
    let mut a = MiniArc::new(vec![1u32, 2]);
    let b = a.clone();
    let t = std::thread::spawn(move || b.iter().sum::<u32>());
    let v = loop {
        match MiniArc::try_unwrap(a) {
            Ok(v) => break v,
            Err(back) => {
                a = back;
                std::thread::yield_now();
            }
        }
    };
    let sum = t.join().unwrap();
    check!(
        "try_unwrap while a thread reads, then drops, its clone",
        (sum, v),
        (3, vec![1, 2])
    );
}

#[test]
fn miri_frees_each_allocation_once() {
    // Under Miri a double free is undefined behaviour and an allocation never freed is a leak.
    let a = MiniArc::new(vec![String::from("a")]);
    let b = a.clone();
    let mut c = MiniArc::new(String::from("c"));
    let d = c.clone();
    MiniArc::make_mut(&mut c).push('!');
    drop(d);
    let back = MiniArc::try_unwrap(a).err().unwrap();
    drop(b);
    check!(
        "after clones, make_mut and try_unwrap",
        (MiniArc::try_unwrap(back).ok(), (*c).clone()),
        (Some(vec![String::from("a")]), String::from("c!"))
    );
}
