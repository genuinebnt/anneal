use solution::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};

/// Whether a type is `Send`. Method resolution picks the inherent method when the bound holds and the trait's otherwise,
/// so the answer is a value the test can check. It works for concrete types only, which is why it is a macro.
#[allow(unused_macros)]
macro_rules! is_send {
    ($t:ty) => {{
        trait Fallback {
            fn probe(&self) -> bool {
                false
            }
        }
        impl<T> Fallback for T {}
        struct P<T>(std::marker::PhantomData<T>);
        #[allow(dead_code)]
        impl<T: Send> P<T> {
            fn probe(&self) -> bool {
                true
            }
        }
        P::<$t>(std::marker::PhantomData).probe()
    }};
}

#[allow(unused_macros)]
macro_rules! is_sync {
    ($t:ty) => {{
        trait Fallback {
            fn probe(&self) -> bool {
                false
            }
        }
        impl<T> Fallback for T {}
        struct P<T>(std::marker::PhantomData<T>);
        #[allow(dead_code)]
        impl<T: Sync> P<T> {
            fn probe(&self) -> bool {
                true
            }
        }
        P::<$t>(std::marker::PhantomData).probe()
    }};
}

/// Counts how many of its kind are alive.
#[allow(dead_code)]
struct Counted(Arc<AtomicUsize>);

#[allow(dead_code)]
impl Counted {
    fn new(live: &Arc<AtomicUsize>) -> Counted {
        live.fetch_add(1, SeqCst);
        Counted(live.clone())
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

#[test]
fn a_slot_of_rc_is_not_sync_either() {
    check!(
        r#"Slot<Rc<u32>> is not Sync"#,
        is_sync!(Slot<Rc<u32>>),
        false
    );
}

#[test]
fn a_cell_can_be_moved() {
    check!(
        r#"Slot<Cell<u32>> is Send"#,
        is_send!(Slot<Cell<u32>>),
        true
    );
}

#[test]
fn a_refcell_can_be_moved_not_shared() {
    check!(
        r#"Slot<RefCell<u32>>: Send, not Sync"#,
        (is_send!(Slot<RefCell<u32>>), is_sync!(Slot<RefCell<u32>>)),
        (true, false)
    );
}

#[test]
fn a_mutex_guard_can_be_shared_not_moved() {
    check!(
        r#"Slot<MutexGuard<u32>>: Sync, not Send"#,
        (
            is_send!(Slot<MutexGuard<'static, u32>>),
            is_sync!(Slot<MutexGuard<'static, u32>>)
        ),
        (false, true)
    );
}

#[test]
fn a_raw_pointer_is_neither() {
    check!(
        r#"Slot<*const u8>"#,
        (is_send!(Slot<*const u8>), is_sync!(Slot<*const u8>)),
        (false, false)
    );
}

#[test]
fn an_arc_of_a_cell_is_not_send() {
    check!(
        r#"Slot<Arc<Cell<u32>>>: Arc<Cell> is neither Send nor Sync"#,
        (
            is_send!(Slot<Arc<Cell<u32>>>),
            is_sync!(Slot<Arc<Cell<u32>>>)
        ),
        (false, false)
    );
}

#[test]
fn an_arc_of_a_mutex_is_both() {
    check!(
        r#"Slot<Arc<Mutex<u32>>>"#,
        (
            is_send!(Slot<Arc<Mutex<u32>>>),
            is_sync!(Slot<Arc<Mutex<u32>>>)
        ),
        (true, true)
    );
}

#[test]
fn a_mutex_is_both() {
    check!(
        r#"Slot<Mutex<u32>>"#,
        (is_send!(Slot<Mutex<u32>>), is_sync!(Slot<Mutex<u32>>)),
        (true, true)
    );
}

#[test]
fn the_value_is_dropped_once() {
    let live = Arc::new(AtomicUsize::new(0));
    let s = Slot::new(Counted::new(&live));
    check!("one alive", live.load(SeqCst), 1);
    drop(s);
    check!("dropped with the slot", live.load(SeqCst), 0);
    let s = Slot::new(Counted::new(&live));
    let inner = s.into_inner();
    check!("into_inner does not drop it", live.load(SeqCst), 1);
    drop(inner);
    check!("and it is dropped once", live.load(SeqCst), 0);
}

#[test]
fn a_slot_moves_to_another_thread_and_back() {
    let s = Slot::new(vec![1u32, 2, 3]);
    let s = std::thread::spawn(move || {
        let mut s = s;
        s.get_mut().push(4);
        s
    })
    .join()
    .unwrap();
    check!("pushed on another thread", s.into_inner(), vec![1, 2, 3, 4]);
}

#[test]
fn four_threads_read_one_slot() {
    let s = Slot::new((1..=1000u64).collect::<Vec<_>>());
    let totals: Vec<u64> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..4)
            .map(|_| sc.spawn(|| s.get().iter().sum::<u64>()))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    check!("four readers of 1..=1000", totals, vec![500_500u64; 4]);
}

#[test]
fn random_slots_hold_what_was_put_in() {
    let mut rng = anneal_prelude::Rng::new(3141);
    for _ in 0..300 {
        let n = rng.below(20);
        let v: Vec<i64> = rng.vec::<i64>(n, -1000, 1000);
        let mut s = Slot::new(v.clone());
        check!(format!("a vector {:?}", v), s.get().clone(), v.clone());
        s.get_mut().push(7);
        let mut want = v;
        want.push(7);
        check!(
            format!("after a push, want {:?}", want),
            s.into_inner(),
            want.clone()
        );
    }
}
