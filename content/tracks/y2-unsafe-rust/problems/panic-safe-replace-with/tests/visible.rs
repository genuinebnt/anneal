use solution::*;

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

thread_local! {
    static DROPS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// A value that records its id when it is dropped. `Default` is id 0.
#[derive(Debug, PartialEq)]
#[allow(dead_code)]
struct Tracked(u32);

impl Default for Tracked {
    fn default() -> Tracked {
        Tracked(0)
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        DROPS.with(|d| d.borrow_mut().push(self.0));
    }
}

#[allow(dead_code)]
fn reset() {
    DROPS.with(|d| d.borrow_mut().clear());
}

#[allow(dead_code)]
fn drops() -> Vec<u32> {
    DROPS.with(|d| d.borrow().clone())
}

#[allow(dead_code)]
fn sorted(mut v: Vec<u32>) -> Vec<u32> {
    v.sort();
    v
}

#[test]
fn replaces_a_string() {
    let mut slot = String::from("a");
    replace_with_or_default(&mut slot, |s| s + "b");
    check!(r#""a" with s + "b""#, slot, "ab".to_string());
}

#[test]
fn the_closure_gets_the_old_value() {
    reset();
    let mut slot = Tracked(1);
    let mut seen = 0;
    replace_with_or_default(&mut slot, |old| {
        seen = old.0;
        Tracked(old.0 + 10)
    });
    check!(r#"Tracked(1) becomes Tracked(11)"#, (seen, slot.0), (1, 11));
}

#[test]
fn the_old_value_is_dropped_once() {
    reset();
    let mut slot = Tracked(1);
    replace_with_or_default(&mut slot, |old| Tracked(old.0 + 10));
    let before = drops();
    drop(slot);
    check!(
        r#"Tracked(1) replaced, then the slot dropped"#,
        (before, drops()),
        (vec![1], vec![1, 11])
    );
}

#[test]
fn returning_the_same_value_drops_nothing_yet() {
    reset();
    let mut slot = Tracked(1);
    replace_with_or_default(&mut slot, |old| old);
    let before = drops();
    drop(slot);
    check!(
        r#"|old| old"#,
        (before, drops()),
        (Vec::<u32>::new(), vec![1])
    );
}

#[test]
fn a_panic_leaves_the_default_and_drops_the_old_value_once() {
    reset();
    let mut slot = Tracked(1);
    let r = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |old| {
            let _own = old;
            panic!("boom")
        })
    }));
    check!("the panic reaches the caller", r.is_err(), true);
    check!("the slot holds the default", slot.0, 0);
    check!("the old value was dropped once", drops(), vec![1]);
    drop(slot);
    check!(
        "then the default is dropped when the slot is",
        drops(),
        vec![1, 0]
    );
}
