//! RECIPE 820 (compilers): a generic monotone dataflow framework (lattice + transfer + worklist) with six classic analyses.
//! LEVEL: intermediate
//! Use in: optimising compilers, linters, IDE "unused variable" checks, bytecode verifiers and any tool that asks "what is true at this program point?".   Run: cargo run --release -p cb-dataflow-analysis-framework
//! COMMON USES: LLVM and GCC passes (liveness for register allocation, available expressions for GVN/CSE, constant propagation, reaching
//! definitions for def-use chains), rustc's MIR borrow checker and `rustc_mir_dataflow` crate (a generic framework with the same
//! shape as this one: an `Analysis` trait with a lattice, a transfer function and a direction), Java/Android bytecode verifiers, security taint analysers.
//! Course: Cornell CS 6120 (Advanced Compilers) dataflow lessons; Moller and Schwartzbach "Static Program Analysis" chapters 5-6.
//!
//! THE FRAMEWORK. A dataflow analysis is a tuple (lattice L, join, bottom, boundary value, transfer function per instruction,
//! direction). If the transfer functions are MONOTONE (a <= b implies f(a) <= f(b)) and L has finite height, the iteration
//! "start every block at bottom, re-apply transfers until nothing changes" reaches the LEAST fixpoint (Kleene / Tarski). The order
//! in which the worklist hands out blocks changes only how fast we get there, never the answer. We run three orders (FIFO, LIFO,
//! priority by reverse postorder) and assert the solutions are identical, then print the number of transfer evaluations.
//! Reverse postorder visits a block after (most of) its predecessors, so forward problems converge in about loop-depth + 2 passes;
//! for BACKWARD problems the mirror order (postorder) is the fast one. rustc's engine does the same (it visits blocks in RPO).
//!
//! THE SIX ANALYSES (forward/backward x may/must is the classic 2x2 table):
//!   reaching definitions   forward  may   (join = union)       "which assignments might have produced this value?"
//!   live variables         backward may   (join = union)       "may this value still be read?"   (dead store elimination, regalloc)
//!   available expressions  forward  must  (join = intersect)   "was `a+b` computed on EVERY path, operands unchanged?" (CSE)
//!   very busy expressions  backward must  (join = intersect)   "is `a+b` computed on EVERY path from here before operands change?" (code hoisting)
//!   constant propagation   forward        lattice Bot < Const(k) < Top per variable (not a bit-vector problem; join of Const 1 and Const 2 is Top)
//!   sign analysis          forward        powerset of {neg, zero, pos}: a tiny abstract interpretation
//! For must-analyses the lattice order is flipped: BOTTOM (the identity of join) is the universal set, which is why unreachable
//! blocks keep "everything" and why the boundary value (empty set at the entry) is what makes the answer non-trivial.
//!
//! HOW WE KNOW IT IS RIGHT (every check below runs on 1500 random CFGs with loops, unreachable blocks and saturating arithmetic):
//!   1. all worklist orders return the same solution, and that solution is a FIXPOINT (in[b] = join of predecessor outs, out[b] = transfer(in[b]));
//!   2. transfer functions are monotone on random pairs a <= join(a, b), and join is commutative and idempotent;
//!   3. SOUNDNESS against a concrete interpreter: on random inputs we record the trace; at every executed program point the
//!      concrete state must be inside the abstract fact (constants equal, signs inside the set, last definition inside the reaching set,
//!      every variable read later is live, available expressions were really computed with the same operand values, very busy
//!      expressions really are evaluated later with the same operand values);
//!   4. FAILURE INJECTION: a deliberately buggy liveness (it forgets that `br x` reads x) is caught by the same checker.
//! Arithmetic is SATURATING so that sign and constant facts stay simple (wrapping would make `pos + pos` possibly negative).
//!
//! Read: Kildall, "A Unified Approach to Global Program Optimization" (POPL 1973; the original lattice formulation, cited by title only);
//! Moller and Schwartzbach, Static Program Analysis https://cs.au.dk/~amoeller/spa/ ;
//! Cornell CS 6120 dataflow lesson https://www.cs.cornell.edu/courses/cs6120/2020fa/lesson/4/ ;
//! rustc dev guide on dataflow https://rustc-dev-guide.rust-lang.org/mir/dataflow.html ;
//! https://en.wikipedia.org/wiki/Data-flow_analysis
//! TRY NEXT:
//!   - [S] Add a `Div` operator to `Op` and make `ConstProp` treat division by `Const(0)` as `Bot`; predict which random programs stop being sound, then run the checker.
//!   - [S] Change `Sign::abs_bin` so Sub of two `pos` values returns `{pos}`; the soundness checker should fail: find the smallest counterexample trace it prints.
//!   - [M] Experiment: with FIFO order, how does the evaluation count of `Liveness` on `ladder(n)` grow with n compared with RPO? Predict the exponent, then fit the printed table.
//!   - [M] Port: write a `DefiniteAssignment` analysis (forward, must) and use it to reject programs that read a variable before assigning it, mimicking rustc's E0381.
//!   - [A] Project: feed `Liveness` into `ssa_register_allocation` (replace its own liveness) and run both on `abstract_interpretation_intervals` programs; or turn `ConstProp` into the interval domain of `abstract_interpretation_intervals` with widening at loop headers.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: ir (the programs), parser (hand-written CFGs as text), framework (the Analysis
// trait and the worklist solver), then the six analyses in analyses/. Then checks, which runs them on a demo and on
// random programs against a concrete interpreter.
mod analyses; // the six classic analyses, each one an Analysis
mod framework; // the Analysis trait, the worklist solver, fixpoint and monotonicity checks
mod ir; // variables, instructions, terminators, blocks, CFGs
mod parser; // the text format for hand-written CFGs

pub mod checks;
