//! RECIPE 821 (compilers): abstract interpretation: interval, sign, parity and reduced-product domains, widening/narrowing, difference bounds.
//! LEVEL: advanced
//! Use in: static analysers that must prove "this array access / division / addition can never go wrong" for ALL inputs without running the program.   Run: cargo run --release -p cb-abstract-interpretation-intervals
//! COMMON USES: Astree (flight-control software proofs of absence of run-time errors), Frama-C's Eva plugin, the Clang Static Analyzer's range
//! constraints, LLVM's ConstantRange / CorrelatedValuePropagation (drops bounds checks and overflow flags), rustc's MIR const-prop and range
//! lints, the JIT range analyses in V8 and HotSpot that remove bounds checks, NASA's IKOS and the Crab library (open-source abstract-interpretation frameworks).
//! Course: Cousot and Cousot, "Abstract interpretation: a unified lattice model for static analysis of programs" (POPL 1977; cited by title only);
//! Moller and Schwartzbach "Static Program Analysis", the material on widening and narrowing.
//!
//! THE IDEA. A program's concrete behaviours are sets of states (undecidable to compute). Pick an ABSTRACT DOMAIN of finitely describable
//! sets (here: intervals [lo,hi], sign sets, parity) related to concrete sets by a GALOIS CONNECTION: alpha (best abstraction of a set)
//! and gamma (the set an abstract value stands for) with  S subset gamma(alpha(S))  and  alpha(gamma(a)) <= a.  Each abstract operation
//! must over-approximate the concrete one: op(x,y) in gamma(op#(a,b)) whenever x in gamma(a), y in gamma(b). Then every fact the analysis derives
//! is TRUE of all executions ("sound"), but it may also say "maybe" about things that are fine ("incomplete"): that is the precision/cost trade-off.
//! We test local soundness (random finite sets, every concrete pair) and global soundness (2000 random programs, concrete runs, every observed value).
//!
//! LOOPS NEED WIDENING. The loop invariant is a least fixpoint over an infinite-height lattice (the interval chain [0,0] < [0,1] < [0,2] ...
//! never stabilises). WIDENING (nabla) jumps an unstable bound to the next THRESHOLD (a constant from the program) or to infinity
//! (here: the i32 limits), which forces convergence in a few steps. NARROWING then re-applies the loop body a fixed number of times
//! (we intersect with F(inv)) to win back precision lost by the jump, e.g. `i < 100` turns [0, MAX] into [0, 100].
//!
//! THE MACHINE MODEL. 32-bit signed integers; `+ - *` that leave the range WRAP (the concrete interpreter does so and records an overflow
//! event); division by zero records an event and yields 0; out-of-bounds table/out accesses record an event and the program continues
//! (so that one run exercises many sites). The analysis raises an ALARM for a check it cannot prove safe; the soundness test asserts that
//! every concrete event happens only at a site that raised an alarm, i.e. "no alarm" really means "proved safe".
//!
//! DOMAINS. Interval (with thresholds), Sign ({neg,zero,pos} powerset), Parity ({even,odd}), and their REDUCED PRODUCT Interval x Parity (each
//! component tightens the other: an even-parity interval [1,6] becomes [2,6]; a singleton interval fixes the parity). Parity alone can prove
//! `100 / (2*k+1)` safe where intervals cannot (k in [-5,5] gives [-9,11] which contains 0). Intervals prove indices where parity cannot.
//! RELATIONAL DOMAINS: intervals lose x - y facts (`z = y - x` where y = x gives [-10,10]). A difference-bound matrix (the "zones" domain, the
//! simplest octagon-style relational domain) stores x_i - x_j <= c, closed by Floyd-Warshall; we verify the closure against brute force.
//!
//! Read: Cousot and Cousot (POPL 1977, title only); Moller and Schwartzbach, Static Program Analysis https://cs.au.dk/~amoeller/spa/ ;
//! Mine, "The Octagon Abstract Domain" (title only; zones/DBM are the subset used here); Cornell CS 6120 lessons https://www.cs.cornell.edu/courses/cs6120/2020fa/ ;
//! https://en.wikipedia.org/wiki/Abstract_interpretation and https://en.wikipedia.org/wiki/Widening_(computer_science)
//! TRY NEXT:
//!   - [S] In `Itv::widen` drop the threshold list (pass an empty slice) and print `An::iters` for the demo loops: how many extra narrowing passes does `Config::narrow` need to recover [0,100]?
//!   - [S] Make `Sign::binop` for `Op::Sub` claim `{pos}` for pos-pos; the local-soundness test `check_ops` should fail: read the counterexample it prints.
//!   - [M] Predict, then measure: if you add a `Mod` operator, which domain (interval, sign, parity) benefits most for proving `x % 2 == 0` guards, and does the reduced product help?
//!   - [M] Port: add a `Bool`-like `assert(cond)` statement and report which asserts each domain proves (use `assume` on the negated condition and check for bottom).
//!   - [A] Project: combine this with `dataflow_analysis_framework` (use its worklist solver over a CFG instead of the structured AST recursion) and with `loop_optimizations` (delete bounds checks the analysis proves safe, then re-run the equivalence test).

// Read the modules in this order: lang (the programs), concrete (what they really do), domains (the abstractions),
// analyzer (the fixpoint engine that runs a program on a domain), and dbm (a relational domain on its own). Then
// checks, which proves each one and builds the report the binary prints.
mod analyzer; // the abstract interpreter: guards, widening, narrowing, alarms
mod concrete; // the oracle: exact 32-bit runs that record values and errors
mod dbm; // difference-bound matrices (zones), closed by Floyd-Warshall
mod domains; // the Dom trait and its four domains
mod lang; // the language: expressions, statements, sites, checks

pub mod checks;
