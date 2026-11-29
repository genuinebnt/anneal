//! RECIPE 823 (compilers): loop optimisations on a CFG IR: natural loops, LICM, strength reduction, unrolling, bounds-check hoisting, plus dependence-driven interchange / fusion / fission.
//! LEVEL: intermediate
//! Use in: optimising compilers (LLVM LICM / IndVars / LoopUnroll / LoopInterchange, GCC, V8 TurboFan, HotSpot C2), query-expression JITs, numeric kernels.   Run: cargo run --release -p cb-loop-optimizations
//!
//! WHY LOOPS: programs spend nearly all their time in loops, so a saving per iteration is multiplied by the trip count.
//! IR: registers hold i64, three arrays of 16 cells, blocks end in `Jmp/Br/Ret`. `Load`/`Store` are UNCHECKED (out of range is
//! an `Ub` error in the interpreter, never legal), the front end emits an explicit `Check(idx, arr)` that traps. This makes bounds
//! checks a visible, optimisable instruction. `CheckRange(lo, hi, arr)` is the hoisted form: "if lo < hi, every index in
//! [lo, hi) is in range". Costs: Mul = 3, Load/Store = 2, everything else (and every terminator) = 1.
//! PART 1, loop structure: Cooper-Harvey-Kennedy dominators (checked against the textbook set intersection on random graphs
//! including irreducible ones), BACK EDGE = edge u->h where h dominates u, NATURAL LOOP = h plus everything that reaches u
//! without passing h. Loops sorted inner first.
//! PART 2, transformations on the CFG (each one is verified on 1500 random programs x 3 inputs by comparing the interpreter
//! before and after; a trap must stay a trap, everything else must be identical):
//!  * LICM. An instruction is hoisted to the preheader when (1) its operands are loop invariant, (2) its destination has ONE def in
//!    the loop and every in-loop use is dominated by that def, and (3) it is SAFE: either its block dominates all loop exits
//!    (so it ran anyway) or it is a pure op whose destination is dead after the loop (speculation is harmless). `Load`/`Check`
//!    can trap so they only get (3a); a Load also needs "no store to that array in the loop". That is why a load in the body of
//!    a top-tested `for` stays put but moves out of a `do-while` (demo). Needs liveness (backward dataflow).
//!  * STRENGTH REDUCTION. A basic induction variable i (`i = i + c`, one def) makes `j = i * k` a recurrence: keep `s = i*k`
//!    initialised in the preheader and bump it by `c*k` right after the increment; replace the Mul by `Mov j, s`. DCE removes the leftovers.
//!  * UNROLL by 4 WITH REMAINDER, for the shape `H: c = i < n; br c, B, X; B: ...; i += step; jmp H`. The new fast loop tests
//!    `i + 3*step < n` and runs four bodies back to back; the ORIGINAL loop stays behind as the remainder loop (no
//!    divisibility assumption). Saves 3 of every 4 loop tests, branches and jumps.
//!  * BOUNDS-CHECK HOISTING. `Check(i + c)` in a counted loop with step 1 that runs every iteration, before the increment, is replaced by one
//!    `CheckRange` in the preheader. Imprecise exceptions: the trap fires BEFORE the loop's earlier side effects, so on a trapping
//!    run memory differs; this is the accepted trade (Java JITs do this too) and why equality ignores memory after a trap.
//! PART 3, affine loop nests (separate tiny IR: 2-deep nests, array subscripts `var + const`): dependence distances by solving
//! the subscript equations, the GCD test on 1-D (checked against brute force: "independent" must never be wrong), then legality:
//!  * INTERCHANGE legal iff every dependence vector stays lexicographically non-negative after swapping its components.
//!  * FUSION is prevented by a dependence from a later iteration of loop A to an earlier one of loop B; FISSION is the same test.
//!  Each "legal" verdict is run against a concrete evaluator; "illegal" verdicts are shown to be non-vacuous by finding a witness
//!  where the transformed nest really computes something else. A tiny LRU cache simulator shows why interchange matters
//!  (stride-N versus stride-1 walks, misses printed).
//! COMMON USES: LLVM passes LICM, IndVarSimplify, LoopStrengthReduce, LoopUnroll, LoopInterchange, LoopFuse/LoopDistribute and
//! the bounds-check elimination of JVM and V8 JITs; polyhedral tools (Polly, Pluto) generalise Part 3.
//! Read: Cooper, Harvey, Kennedy "A Simple, Fast Dominance Algorithm"; Allen and Kennedy "Optimizing Compilers for Modern
//! Architectures" (dependence analysis, interchange, fusion); Muchnick "Advanced Compiler Design and Implementation" (LICM, strength reduction);
//! https://en.wikipedia.org/wiki/Loop_optimization ; https://en.wikipedia.org/wiki/Loop-invariant_code_motion ;
//! https://en.wikipedia.org/wiki/Loop_interchange ; https://en.wikipedia.org/wiki/Strength_reduction
//! TRY NEXT:
//!   - [S] Change the unroll factor `UNROLL` from 4 to 8 and predict the new weighted-cost saving before running; why does a bigger factor stop paying?
//!   - [S] Remove the `dominates all exits` test for `Load` in `licm_loop` and run: which assertion fires first and on what program shape?
//!   - [M] Add `Op::Shl` and teach `strength_reduce` that `x*8` becomes a shift; add a cost of 1 and predict the weighted saving.
//!   - [M] Extend `solve` to subscripts with coefficient 2 (A[2i]) using the GCD test as the filter before the distance solver.
//!   - [A] PROJECT: combine with `ssa_register_allocation`: run LICM first, then allocate registers with K=4 and measure how hoisting raises register pressure (spills) inside the loop.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: ir and interp (the IR and its oracle), cfg and analysis (Part 1: dominators,
// natural loops, liveness), then the passes of Part 2 (licm, strength, unroll, bounds), front (the language the random
// programs are written in), and Part 3 (nests, dependence). Then checks, which proves each one.
mod analysis; // liveness, loop definitions, constants, preheaders, the per-loop driver
mod bounds; // bounds-check hoisting to one CheckRange
mod cfg; // dominators (Cooper-Harvey-Kennedy), back edges, natural loops
mod dependence; // distance vectors, the GCD test, interchange and fusion legality
mod front; // a structured language lowered to the CFG
mod interp; // the oracle: run, count, trap
mod ir; // registers, instructions, blocks, costs
mod licm; // loop-invariant code motion
mod nests; // affine two-deep nests, their evaluator, an LRU cache
mod strength; // strength reduction and dead code elimination
mod unroll; // unroll by four with a remainder loop

pub mod checks;
