//! RECIPE 422 (compilers): a mini compiler backend: CFG, dominators, SSA, optimisation, liveness, register allocation, out-of-SSA.
//! LEVEL: advanced
//! Use in: compilers, JITs, query-expression engines and anything that turns a high-level program into straight machine-like code.   Run: cargo run --release -p cb-ssa-register-allocation
//!
//! PIPELINE (every stage is checked by RUNNING the program, not by eyeballing): structured AST -> three-address IR over a CFG
//! of basic blocks -> dominators (Cooper-Harvey-Kennedy) + dominance frontiers -> SSA (phis at the iterated dominance
//! frontier, renaming down the dominator tree) -> SSA optimisations (constant folding/propagation, copy propagation, dead code
//! elimination, branch folding) -> out-of-SSA (split critical edges, PARALLEL copies sequentialised) -> liveness (backward
//! dataflow to a fixpoint) -> interference graph -> register allocation two ways (Chaitin-Briggs graph colouring and
//! Poletto-Sarkar linear scan, both with spill-and-retry) -> assembly for a K-register machine, which a tiny emulator runs.
//! WHY SSA: every variable has exactly one definition, so "which definition reaches here?" is just the variable name, and
//! optimisations become simple map lookups. Phi nodes merge values at joins. Dominance makes it sound: every use must be
//! dominated by its definition (we assert it).
//! WHY CHK: the iterative dominator algorithm over reverse postorder with a two-finger `intersect` is shorter than
//! Lengauer-Tarjan and as fast in practice on real CFGs; we cross-check it against the textbook set-intersection definition.
//! THE TWO CLASSIC OUT-OF-SSA BUGS, both reproduced here with a naive lowering and then fixed:
//!   * SWAP problem: `a = phi(a0, b); b = phi(b0, a)` are PARALLEL copies; emitting `a = b; b = a` in order loses a value.
//!     Fix: sequentialise the parallel copy, breaking cycles with a temporary.
//!   * LOST-COPY problem: a phi copy placed at the end of a block that also branches elsewhere clobbers a value the other
//!     path still needs. Fix: split critical edges so the copy lives on its own edge block.
//! ALLOCATION: graph colouring simplifies nodes of degree < K, optimistically pushes the cheapest spill candidate when stuck
//! (Briggs), colours in reverse (biased towards move partners so copies vanish), and rewrites spilled variables with
//! load-before-use / store-after-def temporaries that are themselves unspillable, then retries. Spill cost weights uses by
//! 10^loop-depth (loops found from dominator back edges). Linear scan keeps one [start,end] interval per variable and spills
//! the active interval that ends furthest away. Spilled values live in stack slots (`ld`/`st`).
//! Both allocators work after phi lowering, so the IR is no longer SSA there; liveness and interference do not need SSA.
//! COMMON USES: the backend shape of LLVM/Cranelift/V8/HotSpot-style compilers (SSA IR, dominators, linear-scan or graph
//! colouring allocators, parallel-copy resolution), bytecode JITs, shader compilers, and SQL/expression JIT engines.
//! Read: Cooper, Harvey, Kennedy "A Simple, Fast Dominance Algorithm"; Cytron et al. "Efficiently Computing SSA Form";
//! Poletto and Sarkar "Linear Scan Register Allocation" https://web.cs.ucla.edu/~palsberg/course/cs132/linearscan.pdf ;
//! Boissinot et al. "Revisiting Out-of-SSA Translation" https://inria.hal.science/inria-00349925v1/document ;
//! https://en.wikipedia.org/wiki/Static_single-assignment_form and https://en.wikipedia.org/wiki/Register_allocation

// The header above is the old example file's, word for word; its bullet list runs on into the next paragraph.
#![allow(clippy::doc_lazy_continuation)]

// Read the modules in pipeline order: ir (the representation), source (the language and its lowering to a CFG),
// interp (the IR interpreter every check runs), dom, ssa and opt (the middle end), out_of_ssa, liveness, regalloc and
// machine (the back end). Each stage uses only the stages before it.
mod dom; // reverse postorder, dominators (CHK), dominance frontiers, loop depths
mod interp; // run IR: the verification backbone
mod ir; // three-address instructions in basic blocks, with phis
mod liveness; // backward dataflow and the interference graph
mod machine; // code for a K-register machine, and its emulator
mod opt; // constant/copy propagation, folding, DCE, branch folding
mod out_of_ssa; // phis to copies: critical edges, parallel copies
mod regalloc; // graph colouring and linear scan, with spilling
mod source; // the structured source language and its lowering
mod ssa; // phi placement and renaming

pub mod checks;
pub mod corpus;
pub mod demo;
