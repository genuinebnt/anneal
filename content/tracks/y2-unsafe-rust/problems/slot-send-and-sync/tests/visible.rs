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
fn get_reads_the_value() {
    let s = Slot::new(5);
    check!(r#"Slot::new(5)"#, *s.get(), 5);
}

#[test]
fn get_mut_changes_it() {
    let mut s = Slot::new(vec![1]);
    s.get_mut().push(2);
    check!(r#"push into a Slot<Vec>"#, s.get().clone(), vec![1, 2]);
}

#[test]
fn into_inner_gives_the_value_back() {
    let s = Slot::new(String::from("hi"));
    check!(r#"a String"#, s.into_inner(), "hi".to_string());
}

#[test]
fn a_slot_of_strings_can_cross_threads() {
    check!(
        r#"Slot<String> is Send and Sync"#,
        (is_send!(Slot<String>), is_sync!(Slot<String>)),
        (true, true)
    );
}

#[test]
fn an_rc_must_not_cross_threads() {
    check!(
        r#"Slot<Rc<u32>> is not Send"#,
        is_send!(Slot<Rc<u32>>),
        false
    );
}

#[test]
fn a_cell_must_not_be_shared() {
    check!(
        r#"Slot<Cell<u32>> is not Sync"#,
        is_sync!(Slot<Cell<u32>>),
        false
    );
}
