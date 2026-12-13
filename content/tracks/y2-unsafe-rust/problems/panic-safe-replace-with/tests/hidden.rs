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
fn the_panic_payload_is_unchanged() {
    let mut slot = String::from("x");
    let err = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |_| panic!("boom"))
    }))
    .unwrap_err();
    let msg = err.downcast_ref::<&str>().unwrap().to_string();
    check!(r#"panic!("boom")"#, msg, "boom".to_string());
}

#[test]
fn a_string_slot_is_empty_after_a_panic() {
    let mut slot = String::from("keep me");
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |_| panic!("boom"))
    }));
    check!(r#"String slot, f panics"#, slot, String::new());
}

#[test]
fn a_panic_before_touching_the_value_still_drops_it_once() {
    reset();
    let mut slot = Tracked(1);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |_old| -> Tracked { panic!("boom") })
    }));
    check!(
        r#"f panics without using its argument"#,
        (drops(), slot.0),
        (vec![1], 0)
    );
}

#[test]
fn a_value_made_before_the_panic_is_dropped_too() {
    reset();
    let mut slot = Tracked(1);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |old| {
            let _made = Tracked(2);
            let _own = old;
            panic!("boom")
        })
    }));
    check!(
        r#"f makes Tracked(2) and then panics"#,
        (sorted(drops()), slot.0),
        (vec![1, 2], 0)
    );
}

#[test]
fn a_vector_of_values_is_dropped_once() {
    reset();
    let mut slot = vec![Tracked(1), Tracked(2), Tracked(3)];
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |old| {
            let _own = old;
            panic!("boom")
        })
    }));
    check!(
        r#"slot of Vec<Tracked>, f panics"#,
        (sorted(drops()), slot.len()),
        (vec![1, 2, 3], 0)
    );
}

#[test]
fn the_slot_works_again_after_a_panic() {
    reset();
    let mut slot = Tracked(1);
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |_old| -> Tracked { panic!("boom") })
    }));
    replace_with_or_default(&mut slot, |_| Tracked(5));
    check!(
        r#"a panic, then a normal replacement"#,
        (slot.0, drops()),
        (5, vec![1, 0])
    );
}

#[test]
fn a_boxed_slot_is_not_freed_twice() {
    reset();
    let mut slot = Box::new(Tracked(1));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        replace_with_or_default(&mut slot, |old| {
            let _own = old;
            panic!("boom")
        })
    }));
    check!(
        r#"Box<Tracked> slot, f panics"#,
        (drops(), slot.0),
        (vec![1], 0)
    );
}

#[test]
fn a_zero_sized_value() {
    let mut slot = ();
    replace_with_or_default(&mut slot, |u| u);
    check!(r#"slot of ()"#, slot, ());
}

#[test]
fn random_replacements_match_a_model() {
    let mut rng = anneal_prelude::Rng::new(2718);
    for _ in 0..300 {
        reset();
        let mut slot = Tracked(1);
        let mut model_id = 1u32;
        let mut model_drops: Vec<u32> = Vec::new();
        let steps = rng.below(12) + 1;
        let mut log = String::new();
        for step in 0..steps {
            let next_id = 10 + step as u32;
            let panics = rng.bool();
            log.push_str(if panics { "panic, " } else { "ok, " });
            let r = catch_unwind(AssertUnwindSafe(|| {
                replace_with_or_default(&mut slot, |old| {
                    if panics {
                        let _own = old;
                        panic!("planned");
                    }
                    Tracked(next_id)
                })
            }));
            check!(format!("steps so far: {log}"), r.is_err(), panics);
            model_drops.push(model_id);
            model_id = if panics { 0 } else { next_id };
            check!(format!("steps so far: {log}"), slot.0, model_id);
            check!(format!("steps so far: {log}"), drops(), model_drops.clone());
        }
        drop(slot);
        model_drops.push(model_id);
        check!(format!("steps: {log}"), drops(), model_drops);
    }
}
