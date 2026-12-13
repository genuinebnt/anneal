//! RECIPE 824 (compilers): symbolic and concolic execution with a DPLL(T)-lite solver (boolean core + bounded linear-integer theory), state merging, bug finding and bounded proofs.
//! LEVEL: advanced
//! Use in: test generation, bug finding and bounded verification of small programs; the engine room of KLEE/SAGE-style tools.   Run: cargo run --release -p cb-symbolic-execution-smt-lite
//!
//! WHAT: a tiny imperative language (integer variables, linear arithmetic, if, while, assume, assert) executed three ways.
//!   1. CONCRETE interpreter: the oracle. Every claim below is replayed or compared against it.
//!   2. SYMBOLIC engine: program inputs are unknowns. Each variable holds a LINEAR EXPRESSION over the unknowns, and a PATH
//!      CONDITION (a boolean formula) records which branches were taken. At a branch both sides are checked for feasibility
//!      with the solver and the state FORKS when both are possible. At `assert c` the solver is asked whether
//!      (path condition AND NOT c) is satisfiable; a model is a COUNTEREXAMPLE input. If it is unsatisfiable on every path the
//!      assertion is PROVED (within the loop bound). Loops are unrolled up to a bound; paths that would exceed it are counted
//!      as `bound hits` and are the reason a bounded "no bug found" is not an unbounded proof.
//!   3. STATE MERGING: instead of forking at an `if`, the two end states are joined into one: every variable that differs
//!      becomes a fresh unknown `v` DEFINED by `guard_i => v = value_i` (an `ite`). One path survives, but the solver
//!      formulas get harder. This is the classic trade-off (veritesting, KLEE `--use-merge`): fewer paths, harder queries.
//!      Two details keep the formulas from exploding. (a) `guard_i` is only what state i added AFTER the states forked; the
//!      shared prefix of the path conditions is kept once. Copying whole path conditions grew them about 4x per merge
//!      (13, 67, 283, ... 294907 nodes after 8 merges) until DPLL, which recurses once per decision, overflowed the stack.
//!      (b) The definitions live OUTSIDE the path condition, so an outer merge never copies an inner merge's definitions into
//!      its guards; a query pulls in just those of the variables it mentions, transitively (cone-of-influence slicing).
//!   4. CONCOLIC testing (DART / SAGE): run the program on a concrete input while tracking the symbolic path condition on the
//!      side, then NEGATE each branch constraint in turn (keeping the prefix), solve, and run the new input. GENERATIONAL
//!      search gives each child the index after the decision it negated and only negates later ones, so (with an exact solver
//!      and shadow, as here) every feasible path gets exactly one concrete run. It only negates branches of paths that
//!      really ran. In real tools, where the shadow is imprecise, a wrong guess just costs a wasted (divergent) run.
//!
//! THE SOLVER (`solve_f`), DPLL(T) in miniature:
//!   * formulas are in negation normal form over ATOMS `sum(c_i * x_i) + k <= 0` (equality = two atoms, disequality = a
//!     disjunction), all unknowns are BOUNDED integers;
//!   * Plaisted-Greenbaum/Tseitin encoding turns the formula into CNF over boolean variables (one per distinct atom, one per
//!     and/or node);
//!   * the BOOLEAN CORE is DPLL: unit propagation, then branch on a literal of the first unsatisfied clause;
//!   * the THEORY SOLVER decides whether a conjunction of atoms (an atom set to false means its integer negation
//!     `-sum - k + 1 <= 0`) has an integer solution: interval (bounds) propagation to a fixpoint plus bisection of domains. It is
//!     complete because the domains are finite; that finiteness is the "bit-blast fallback" in spirit (every solution is a point
//!     in a box). Fourier-Motzkin would decide the rational relaxation of the same conjunction but is incomplete for integers;
//!   * on a theory conflict the solver MINIMISES the conflicting literal set (deletion) and LEARNS its negation as a clause
//!     (a theory lemma), the same step as in Z3/CVC5 minus watched literals and 1UIP (see sat_solver_cdcl for those).
//!
//! VERIFICATION: (a) the solver agrees with brute force over a small box on 3000 random constraint sets and every model
//! satisfies the formula; (b) a suite of 12 buggy and 6 safe programs: the set of assertions each engine can break equals the
//! set found by exhaustive concrete execution, every counterexample is REPLAYED concretely and trips exactly that assertion, and
//! the safe programs report nothing; (c) the sets of explored paths of the symbolic engine and the concolic driver are equal;
//! (d) the same checks on 400 random programs with nested ifs, input-bounded loops, assumes and several asserts; (e) the
//! concolic driver never runs a path twice or leaves its predicted prefix; (f) merged path conditions stay linear in size.
//!
//! COMMON USES: KLEE (symbolic execution of C/LLVM), Microsoft SAGE and DART (concolic fuzzing), angr and other binary
//! analysers, Java PathFinder / SPF, Rust verifiers such as Kani and Prusti (bounded model checking and deductive proofs use
//! the same path-condition ideas), property-based test generators, and SMT solvers (Z3, CVC5, Yices) built as CDCL(T).
//! Read: Godefroid, Klarlund, Sen "DART: Directed Automated Random Testing" (PLDI 2005, title only, not re-read here);
//! Cadar et al. "KLEE: Unassisted and Automatic Generation of High-Coverage Tests" (OSDI 2008, title only);
//! King "Symbolic Execution and Program Testing" (CACM 1976, title only); Nieuwenhuis, Oliveras, Tinelli "Solving SAT and SAT
//! Modulo Theories: From an abstract DPLL procedure to DPLL(T)" (J. ACM 2006, title only);
//! https://klee-se.org/ ; https://en.wikipedia.org/wiki/Symbolic_execution ; https://en.wikipedia.org/wiki/Concolic_testing
//! TRY NEXT:
//!   - [S] In `dpll`, try the NEGATIVE phase of the picked literal first (`[-l, l]`), run the 3000-case test and compare the
//!     printed theory calls; predict the direction first.
//!   - [S] In `demo_loop_bound`, widen the input range of `loop_sum_wide` to (0, 20): predict which of its assertions then
//!     fail and explain why `bound hits` cannot be zero at bound 12, so that run proves nothing.
//!   - [M] Add multiplication of two unknowns by concretising one operand to a model value on first use (as KLEE does) and
//!     show with a program that this loses completeness while staying sound for the counterexamples it reports.
//!   - [M] Add array reads `a[i]` with a symbolic index: encode as an `ite` chain over the finite array and prove an
//!     out-of-bounds access impossible for a guarded program.
//!   - [A] PROJECT: combine with `sat_solver_cdcl`: replace the DPLL core of `solve_f` by its CDCL solver (watched literals,
//!     1UIP, backjumping) and keep the bounds theory as a theory propagator that returns explanations; compare `theory_calls`.

// Read the modules in pipeline order: the solver first (formula, theory, solver), then the language (lang) and its
// concrete interpreter, the oracle (concrete). Then the two ways to explore a program: symbolic (fork or merge) and
// concolic. Then checks, which compares all of them with the oracle.
mod concolic; // 4: DART / SAGE generational search
mod concrete; // 1: the concrete interpreter and the brute-force oracle
mod formula; // linear expressions and NNF formulas
mod lang; // the object language and its builders
mod solver; // DPLL(T): Tseitin, the boolean core, learnt theory lemmas
mod symbolic; // 2 and 3: the symbolic engine, forking or merging states
mod theory; // bounded linear integer arithmetic: propagation and bisection

pub mod checks;

pub use concolic::{Dart, dart};
pub use concrete::{Res, brute_force_failures, run_concrete};
pub use lang::{
    Cond, Expr, Program, Rel, Stmt, add, asg, assert_, cand, cmp, cnot, eq, ge, gt, iff, k, leq,
    lt, mul, ne, prog, sub, v,
};
pub use symbolic::Engine;
