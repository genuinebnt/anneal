//! RECIPE 420 (memory): garbage collection algorithms on a simulated managed heap, checked by a reachability oracle.
//! LEVEL: advanced
//! Use in: language runtimes (JVM/Go/V8/CPython-style), scripting engines, game engines, any system with a managed heap.   Run: cargo run --release -p cb-garbage-collectors
//!
//! WHAT: five classic collectors over one simulated heap model: objects have a header (live flag, colour/mark,
//! age, remembered bit, refcount, forwarding slot), a type tag, a payload word and NF reference fields; they live in
//! a `Vec` arena and are addressed by `u32` handles (`Ref`), with a root-slot array playing the role of the stack.
//!   (a) MARK-SWEEP with an explicit mark stack (no recursion, so a 100k-long list cannot overflow the call stack),
//!       an intrusive FREE LIST threaded through dead objects, and a sweep pass.
//!   (b) TRI-COLOUR INCREMENTAL marking (white = unvisited, grey = queued, black = scanned) interleaved with the
//!       mutator, protected by Dijkstra's INSERTION WRITE BARRIER (shade the target of every pointer store). We
//!       show the lost-object bug when the barrier is switched off. Roots are re-scanned at termination because
//!       stack writes carry no barrier (the original Dijkstra design; Go used this before its hybrid barrier).
//!   (c) CHENEY SEMISPACE COPYING: evacuate roots into to-space, then a scan pointer chases the copy frontier
//!       (a BFS queue that lives inside the to-space itself); FORWARDING pointers keep sharing and cycles intact.
//!       Output is compacted: allocation becomes a bump, and dead objects cost nothing (work is proportional to LIVE data).
//!   (d) GENERATIONAL: nursery + old generation. Survivors age; reaching PROMOTE_AGE copies them to the old space.
//!       Old objects are not traced in a minor collection, so an old->young pointer would be invisible: the WRITE
//!       BARRIER records the old object in a REMEMBERED SET, which a minor GC treats as extra roots.
//!   (e) REFERENCE COUNTING: immediate reclamation (no pauses beyond cascades), but cycles leak by design. A
//!       backup cycle collector using TRIAL DELETION (subtract internal references; what remains is externally
//!       referenced, trace from it; the rest is cyclic garbage, as in CPython's gc module) reclaims them.
//!
//! WHY the oracle: a GC bug is silent corruption, so every collector is driven by the same seeded RANDOM MUTATOR
//! (allocate, link, unlink, make cycles, drop/copy roots, mutate payloads) that also updates a plain model graph
//! which never frees anything. After each collection we assert (1) every reachable object survives with the same
//! tag/payload and an ISOMORPHIC graph (sharing and cycles preserved, even when objects moved), (2) for exact
//! collections the live count equals the reachable count (RC: reachable + exactly the cyclic garbage), and (3)
//! heap invariants (free list sane, no dangling pointers, tri-colour invariant, remembered-set coverage, RC
//! equals real in-degree). Payloads are unique per allocation so a pointer to a recycled slot is caught.
//!
//! RUST VS THESE SCHEMES: Rust does memory management at COMPILE time. Ownership gives every value one owner,
//! `Drop` runs exactly where the owner dies, and the borrow checker proves no reference outlives its referent, so there is
//! no collector, no pause and no header on the object. The price is that graphs with sharing and cycles need
//! indices (like this file's arena), `Rc<RefCell<..>>` (this file's scheme (e), including its cycle leak, fixed
//! by `Weak`), or a GC library. A tracing runtime pays at RUN time (barriers, pauses, 2x space for copying) to let
//! programs build any graph freely.
//!
//! COMMON USES: the JVM's generational collectors (nursery copying, old-gen mark/compact, card-marking
//! barriers), Go's concurrent tri-colour mark-sweep with write barriers, CPython's refcounting plus a cyclic
//! collector, Lua/JavaScript engines (incremental/generational marking), Lisp/ML runtimes (Cheney-style
//! copying nursery), Swift/ObjC ARC (RC, cycles broken by weak refs).
//! Read: "The Garbage Collection Handbook" (Jones, Hosking, Moss) https://gchandbook.org/   "The Rust Programming
//! Language", ch. 4 https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html

// Read the modules in this order: heap (the object model, the `Heap` trait and the free-list arena), then the five
// collectors from simplest to most involved, then `checks`, which holds the oracle, the random mutator and the scripted
// scenarios. Every collector implements `Heap`, so the same checks run on all of them.
mod cheney; // (c) semispace copying with forwarding pointers
mod generational; // (d) nursery + old space, remembered set
mod heap; // the object model, the Heap trait, the free-list arena
mod incremental; // (b) tri-colour marking with a Dijkstra barrier
mod mark_sweep; // (a) mark stack + sweep onto a free list
mod refcount; // (e) reference counting + trial-deletion cycle collector

pub mod checks;

pub use cheney::Cheney;
pub use generational::Generational;
pub use heap::{Heap, NF, NIL, Ref, View};
pub use incremental::Incremental;
pub use mark_sweep::MarkSweep;
pub use refcount::RefCount;

/// One of each collector, in the order the report lists them. The last one is reference counting without its cycle
/// collector, which leaks cyclic garbage on purpose.
pub fn collectors() -> Vec<Box<dyn Heap>> {
    vec![
        Box::new(MarkSweep::new()),
        Box::new(Incremental::new(true)),
        Box::new(Cheney::new()),
        Box::new(Generational::new(true)),
        Box::new(RefCount::new(true)),
        Box::new(RefCount::new(false)),
    ]
}
