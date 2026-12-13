//! The public API, used the way a reader would: build a heap, make a graph, drop a root, collect.

use garbage_collectors::checks::drive;
use garbage_collectors::{
    Cheney, Generational, Heap, Incremental, MarkSweep, NIL, RefCount, collectors,
};

/// A two-object cycle reachable from root 0, and one more object reachable from root 1, which is then dropped.
fn build(h: &mut dyn Heap) -> [garbage_collectors::Ref; 2] {
    let mut roots = [NIL; 2];
    let (a, b, c) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
    h.set_root(&mut roots, 0, a);
    h.set_field(a, 0, b);
    h.set_field(b, 0, a);
    h.set_root(&mut roots, 1, c);
    h.set_root(&mut roots, 1, NIL);
    roots
}

#[test]
fn every_collector_keeps_what_is_reachable_and_frees_the_rest() {
    let heaps: Vec<Box<dyn Heap>> = vec![
        Box::new(MarkSweep::new()),
        Box::new(Incremental::new(true)),
        Box::new(Cheney::new()),
        Box::new(Generational::new(true)),
        Box::new(RefCount::new(true)),
    ];
    for mut h in heaps {
        let mut roots = build(h.as_mut());
        h.collect(&mut roots);
        assert_eq!(h.live_objects(), 2, "{}", h.name());
        let a = h.view(roots[0]).expect("the root survives");
        let b = h.view(a.fields[0]).expect("its cycle partner survives");
        assert_eq!(
            (a.payload, b.payload, b.fields[0]),
            (1, 2, roots[0]),
            "{}",
            h.name()
        );
        assert!(h.check_invariants(&roots).is_ok(), "{}", h.name());
    }
}

#[test]
fn the_collector_list_names_six_heaps() {
    let names: Vec<_> = collectors().iter().map(|h| h.name()).collect();
    assert_eq!(names.len(), 6);
    assert_eq!(names[0], "mark-sweep");
    assert!(collectors().last().unwrap().leaks_cycles());
}

#[test]
fn a_short_verified_run_reports_its_work() {
    let mut h = MarkSweep::new();
    let r = drive(&mut h, 42, 2_000, 8, true).expect("the oracle agrees");
    assert!(r.allocs > 0 && r.checks > 0 && r.cycles > 0);
    assert!(r.max_live >= h.live_objects());
}
