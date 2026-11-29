//! Scripted scenarios, one per collector. Each forces the case its collector exists for (a cycle, the lost-object
//! schedule, a move, an old-to-young pointer, a leaked cycle), asserts the outcome and returns the line the demo prints.

use crate::checks::oracle::{Model, check_graph};
use crate::cheney::Cheney;
use crate::generational::{Generational, is_old};
use crate::heap::{Heap, NIL, Ref};
use crate::incremental::Incremental;
use crate::mark_sweep::MarkSweep;
use crate::refcount::RefCount;

fn both(h: &mut dyn Heap, m: &mut Model, tag: u8, payload: u64) -> (Ref, usize) {
    (h.alloc(tag, payload), m.alloc(tag, payload))
}
fn link(h: &mut dyn Heap, m: &mut Model, a: (Ref, usize), i: usize, b: (Ref, usize)) {
    h.set_field(a.0, i, b.0);
    m.objs[a.1].fields[i] = Some(b.1);
}

pub fn demo_mark_sweep() -> String {
    let mut h = MarkSweep::new();
    let mut roots = [NIL; 4];
    let (a, b, c) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
    h.set_field(a, 0, b);
    h.set_field(b, 0, c);
    let (x, y, g) = (h.alloc(1, 10), h.alloc(1, 11), h.alloc(1, 12));
    h.set_field(x, 0, y);
    h.set_field(y, 0, x); // unreachable cycle: tracing does not care, RC would
    roots[0] = a;
    assert_eq!(h.live_objects(), 6);
    h.collect(&mut roots);
    assert_eq!(h.live_objects(), 3);
    assert!([x, y, g].iter().all(|&r| h.view(r).is_none()));
    let z = h.alloc(2, 99);
    assert!(
        [x, y, g].contains(&z),
        "allocation reuses a freed slot from the free list"
    );
    // A 100k-object list: a recursive marker would blow the stack, the explicit stack does not care.
    let mut head = NIL;
    for i in 0..100_000u64 {
        let n = h.alloc(3, 1000 + i);
        h.set_field(n, 0, head);
        head = n;
    }
    roots[1] = head;
    h.collect(&mut roots);
    assert_eq!(
        h.live_objects(),
        3 + 100_000,
        "a,b,c + the list; the unrooted z was freed"
    );
    format!(
        "(a) mark-sweep: cycle freed, slot reused, 100k-long list marked without recursion (live {})",
        h.live_objects()
    )
}

/// The classic lost-object schedule. Returns true if a reachable object was freed.
fn lost_object_schedule(barrier: bool) -> bool {
    let mut h = Incremental::new(barrier);
    let mut roots = [NIL; 3];
    let (a, b, c) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
    h.set_field(a, 0, b);
    h.set_field(b, 0, c);
    roots[0] = a;
    h.begin(&roots); // A grey
    assert_eq!(h.mark_step(1), 1); // A black, B grey, C still white
    roots[1] = h.view(b).unwrap().fields[0]; // mutator loads C into a (already scanned) register...
    h.set_field(a, 1, roots[1]); // ...stores it into the BLACK object A (the barrier fires here)...
    h.set_field(b, 0, NIL); // ...and removes the only other path.
    roots[1] = NIL;
    h.finish_mark(&roots);
    h.sweep_step(usize::MAX);
    h.view(c).is_none() // C is reachable via A.f1; was it freed?
}

pub fn demo_incremental() -> String {
    assert!(
        lost_object_schedule(false),
        "without the barrier the reachable object C is freed"
    );
    assert!(
        !lost_object_schedule(true),
        "the insertion barrier shades C and saves it"
    );
    "(b) incremental: barrier OFF loses reachable object C; barrier ON keeps it (Dijkstra insertion barrier)"
        .to_string()
}

pub fn demo_cheney() -> String {
    let (mut h, mut m, mut roots) = (Cheney::new(), Model::new(2), [NIL; 2]);
    for i in 0..5 {
        both(&mut h, &mut m, 9, 500 + i); // garbage, allocated first so live data must slide down
    }
    let (a, b, c) = (
        both(&mut h, &mut m, 0, 1),
        both(&mut h, &mut m, 0, 2),
        both(&mut h, &mut m, 0, 3),
    );
    let shared = both(&mut h, &mut m, 1, 4);
    link(&mut h, &mut m, a, 0, b);
    link(&mut h, &mut m, b, 0, c);
    link(&mut h, &mut m, c, 0, a); // cycle
    link(&mut h, &mut m, a, 1, shared);
    link(&mut h, &mut m, b, 1, shared); // sharing
    roots[0] = a.0;
    m.roots[0] = Some(a.1);
    roots[1] = shared.0;
    m.roots[1] = Some(shared.1);
    let before = roots;
    assert_eq!(h.live_objects(), 9);
    h.collect(&mut roots);
    assert_ne!(before, roots, "addresses change when objects move");
    assert_eq!(
        h.live_objects(),
        4,
        "dead objects are not even touched; space is compacted"
    );
    assert_eq!(
        check_graph(&h, &roots, &m),
        Ok(4),
        "same graph: cycle and sharing preserved"
    );
    assert_eq!(
        roots,
        [0, 1],
        "roots are evacuated first, so to-space starts with them, densely"
    );
    format!(
        "(c) cheney: roots {before:?} -> {roots:?}, 9 objects -> 4 compacted, cycle + sharing intact"
    )
}

fn old_to_young(barrier: bool) -> bool {
    let mut g = Generational::new(barrier);
    let mut roots = [NIL; 2];
    roots[0] = g.alloc(0, 1);
    g.minor(&mut roots, 2);
    g.minor(&mut roots, 2); // second survival promotes (age 2)
    assert!(is_old(roots[0]));
    roots[1] = g.alloc(0, 2); // young object only reachable through the old one after the next lines
    g.set_field(roots[0], 0, roots[1]);
    assert_eq!(g.rset.len(), usize::from(barrier));
    roots[1] = NIL;
    g.minor(&mut roots, 2);
    let target = g.view(roots[0]).unwrap().fields[0];
    g.view(target).is_some_and(|v| v.payload == 2) // survived?
}

pub fn demo_generational() -> String {
    assert!(
        old_to_young(true),
        "remembered set keeps the young child alive"
    );
    assert!(
        !old_to_young(false),
        "without the barrier the old->young pointer is lost"
    );
    "(d) generational: old->young pointer survives a minor GC with the barrier, is lost without it"
        .to_string()
}

pub fn demo_refcount() -> String {
    let mut h = RefCount::new(false);
    let mut roots = [NIL; 3];
    let (a, b, t) = (h.alloc(0, 1), h.alloc(0, 2), h.alloc(0, 3));
    h.set_root(&mut roots, 0, a);
    h.set_field(a, 0, b);
    h.set_field(b, 0, a); // cycle a <-> b
    h.set_field(b, 1, t); // tail hangs off the cycle
    let (c, d) = (h.alloc(0, 4), h.alloc(0, 5));
    h.set_root(&mut roots, 1, c);
    h.set_field(c, 0, d);
    h.set_root(&mut roots, 0, NIL);
    h.set_root(&mut roots, 1, NIL);
    assert!(
        h.view(c).is_none() && h.view(d).is_none(),
        "acyclic garbage is freed immediately"
    );
    assert_eq!(h.live_objects(), 3, "the cycle and its tail leak");
    assert!(h.check_invariants(&roots).is_ok());
    h.collect(&mut roots); // trial deletion
    assert_eq!(h.live_objects(), 0);
    "(e) refcount: cascade freed c,d at once; cycle a<->b + tail leaked (3 objects) until trial deletion reclaimed them"
        .to_string()
}
