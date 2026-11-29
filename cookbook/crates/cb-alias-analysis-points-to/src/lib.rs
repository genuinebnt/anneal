//! RECIPE 822 (compilers): pointer / alias analysis: Andersen (inclusion), Steensgaard (unification), field, flow and context sensitivity.
//! LEVEL: advanced
//! Use in: optimisers that must know whether two memory operations may touch the same cell, escape analysis, call graph construction, bug finders.   Run: cargo run --release -p cb-alias-analysis-points-to
//!
//! QUESTION: "can `*p` and `*q` name the same memory?" Everything that reorders, hoists or removes a load/store needs it.
//! IR: a heap language with `x = new` (allocation SITE), `x = null`, `x = y`, `x = y.f`, `x.f = y`, `x = call f(y)` and a
//! non-deterministic `if`. Objects have NF=2 fields that hold pointers. A tiny builder + line parser creates the demos.
//! ANALYSES (all start from the same list of four constraint kinds, `Addr`, `Copy`, `Load`, `Store`):
//!  * ANDERSEN (inclusion based, O(n^3) worst case): `x = y` means pts(x) CONTAINS pts(y). Solved on a constraint graph with a
//!    worklist. DIFFERENCE PROPAGATION: a node pushes only the objects that are new since its last visit. CYCLE ELIMINATION: nodes
//!    on a copy-edge cycle have equal sets, so a Tarjan SCC pass collapses them into one union-find representative (we run it before
//!    solving and whenever the worklist drains, "periodic" collapse; production solvers detect cycles lazily).
//!  * STEENSGAARD (unification based, almost linear): `x = y` UNIFIES pts(x) with pts(y) in a union-find; the two classes become
//!    one, recursively merging what they point to. Fast, coarser: `p = &a; q = &b; r = p; r = q;` makes a and b one class.
//!  * FIELD SENSITIVITY on/off: with it off every field index is folded to 0 (one summary cell per object).
//!  * FLOW SENSITIVITY: a per-statement state (var -> set, (object, field) -> set). A store through a pointer that MUST target a
//!    single non-null object is a STRONG UPDATE (overwrite); otherwise WEAK (union). The special element NULL is tracked precisely
//!    so we know when the singleton is really non-null (storing through null is a no-op in the concrete semantics, so a strong
//!    update through a maybe-null pointer would be unsound). `if` joins by union. No loops here, so each site runs at most once and
//!    one abstract object per (site, calling context) really is one concrete object.
//!  * HEAP ABSTRACTION by allocation site: every object created by the same `new` is one abstract object.
//!  * CONTEXT SENSITIVITY (k-CFA, k=0 or 1): with k=1 a function body is analysed once per call site (locals AND heap objects it
//!    allocates are cloned per call site, "heap cloning"), so `id(a)` and `id(b)` stop contaminating each other.
//! VERIFICATION: a concrete interpreter runs 1500 random programs (random branch choices). At EVERY main-level statement and at the
//! end: every concrete pointer value is in the abstract set, every equal concrete pair is reported may-alias, every concrete
//! field value is in the abstract field set (flow-sensitive: also null-ness). Precision lattice asserted on every program:
//! flow-sensitive(end) <= Andersen k=1 <= Andersen k=0 <= Steensgaard (as sets of may-alias pairs), field-sens <= field-insens.
//! Then a timing table on large generated programs: difference propagation and cycle elimination on/off vs Steensgaard.
//! RUST: `&mut T` is guaranteed unique and `&T` guarantees no mutation behind it (except UnsafeCell). Rustc therefore emits LLVM
//! `noalias` on such parameters: the optimiser gets, for free and from the TYPE SYSTEM, the answer a points-to analysis has to
//! compute expensively (and conservatively across function boundaries). C needs `restrict` and trust. Result: Rust can keep values
//! in registers across stores, vectorise `a[i] = b[i] + 1` without runtime overlap checks, and reorder loads (see main()).
//! COMMON USES: LLVM's alias analysis stack (BasicAA, TBAA, plus pointer-analysis research tools), Doop and Soot/SPARK (Java
//! call-graph and taint analyses use Andersen-style points-to), escape analysis in JIT compilers, Rust's noalias metadata.
//! Read: Andersen, "Program Analysis and Specialization for the C Programming Language" (PhD thesis 1994); Steensgaard,
//! "Points-to Analysis in Almost Linear Time" (POPL 1996), cited by title only (not opened); Smaragdakis and Balatsouras, "Pointer
//! Analysis" https://yanniss.github.io/points-to-tutorial15.pdf ; LLVM LangRef (noalias) https://llvm.org/docs/LangRef.html ;
//! https://doc.rust-lang.org/nomicon/aliasing.html ; https://en.wikipedia.org/wiki/Alias_analysis
//! TRY NEXT:
//!   - [S] `demo_field` runs only Andersen. Predict whether field-sensitive and field-insensitive Steensgaard report x3/x4
//!     as aliases, then add the two `run_steens` calls and check.
//!   - [S] In `Andersen::run` in `timing_table`, switch off only `diff` (keep cycle elimination) for the 900-statement program: predict `moved`,
//!     then compare it with both table columns.
//!   - [M] Make `collapse` lazy: detect a cycle only when `add_edge` closes one (search from `b` back to `a`); count how many SCC passes you save.
//!   - [M] Extend `fs_exec` with a `while` loop: iterate to a fixpoint, and note why strong updates now need a "single concrete object" check.
//!   - [A] PROJECT: feed the may-alias pairs into `loop_optimizations` so its LICM refuses to hoist a `Load` past a store that may alias, then measure hoists lost per analysis.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: ir (the heap language), constraints (what the analyses solve), then the three
// solvers from fastest and coarsest to slowest and finest: steensgaard, andersen, flow. Then checks, which runs them
// against a concrete interpreter and against each other.
mod andersen; // inclusion constraints, worklist, difference propagation, cycle elimination
mod constraints; // Addr, Copy, Load, Store from a program, per configuration
mod flow; // the flow-sensitive analysis with strong updates
mod ir; // the heap language, its builder, parser and printer
mod steensgaard; // unification in a union-find

pub mod checks;
