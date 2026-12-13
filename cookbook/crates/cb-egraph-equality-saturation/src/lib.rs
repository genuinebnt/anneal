//! RECIPE 825 (compilers): e-graphs and equality saturation (egg): hash-consed e-nodes, congruence closure with deferred rebuilding, e-matching, rewrite rules, a backoff scheduler, constant folding as an analysis, and cost-based extraction.
//! LEVEL: advanced
//! Use in: optimisers that must choose between many equivalent forms without committing to a rewrite order (compilers, numeric-accuracy tools, tensor-graph optimisers, SMT solvers).   Run: cargo run --release -p cb-egraph-equality-saturation
//!
//! THE PROBLEM: a classic optimiser applies rewrites destructively, so the ORDER matters (the phase-ordering problem):
//! `(a*2)/2` -> `a` needs a different order than `a*2` -> `a<<1` first. An e-graph keeps ALL equivalent versions at once.
//!   * E-NODE: an operator whose children are e-CLASSES (not terms). `Add(c1, c2)`.
//!   * E-CLASS: a set of e-nodes known to be equal. A whole exponential set of terms is represented in linear space.
//!   * HASH-CONSING (`memo`): canonical e-node -> class, so an identical node is never created twice.
//!   * UNION-FIND over class ids; `merge(a, b)` unions two classes (that is how a rewrite "fires").
//!   * CONGRUENCE: if a = b then f(a) = f(b). After merges the hash-cons table is stale (two nodes became identical after
//!     canonicalising their children). egg's insight is to DEFER the repair: merge freely during a rewrite phase, then call
//!     `rebuild` once, which processes a worklist of changed classes and re-canonicalises only their PARENT nodes.
//!   * E-MATCHING: find every (class, substitution) where a pattern with variables matches some e-node in the class (a
//!     backtracking search through classes, not terms).
//!   * ANALYSIS: per-class data kept up to date through merges. Here: the constant value of a class, so `(+ 1 2)` becomes
//!     class-equal to `3` (constant folding is not a rewrite rule, it is a lattice-valued fact).
//!   * SATURATION LOOP: (1) search all rules, collecting matches, (2) apply all matches, (3) rebuild; repeat until no
//!     change (SATURATED) or a budget (iterations, nodes) runs out. Associativity+commutativity+distributivity never saturate
//!     on non-trivial terms, so a BACKOFF SCHEDULER bans a rule that produces too many matches, for a growing number of
//!     iterations (the same idea as egg's `BackoffScheduler`).
//!   * EXTRACTION: choose the cheapest term in a class. With a monotone cost function (cost of a node >= sum of children),
//!     a bottom-up fixpoint (Bellman-Ford over classes: cost[c] = min over nodes) is the exact dynamic program for TREE cost,
//!     with no ILP. When shared sub-terms are paid for once (DAG cost) optimal extraction is NP-hard, so there is a second,
//!     GREEDY DAG extractor: each class remembers its whole chosen sub-DAG, a candidate node unions its children's choices and
//!     is charged once per distinct class. It is a heuristic: compared with an exhaustive branch-and-bound on small e-graphs.
//!
//! VERIFICATION (everything is checked by running):
//!   1. every rewrite rule is sound: lhs and rhs evaluate equally on random variable values (wrapping i64 semantics);
//!   2. congruence invariants after `rebuild`: random adds and merges are compared with an independent brute-force
//!      congruence closure (naive union-find, repeat to fixpoint), and the hash-cons table is canonical;
//!   3. the tree extractor matches an independent layered dynamic program (cheapest term of depth <= d, for d = 1, 2, ...);
//!      the greedy DAG extractor is never below the exhaustive DAG optimum, and a hand-built e-graph separates the two costs;
//!   4. the best cost reached on a finite (terminating) rule set does not depend on rule order;
//!   5. 2000 random expressions are saturated, extracted, and evaluated on random inputs against the original term.
//!
//! COMMON USES: the `egg` library and `egglog`; Herbie (rewrites floating point expressions for accuracy, built on egg);
//! Cranelift's mid-end (acyclic e-graphs, see the RFC below) for GVN, LICM and algebraic rewrites; tensor graph
//! superoptimisers (TASO/TENSAT-style); the Simplify prover (Detlefs, Nelson, Saxe) and SMT solvers use the same congruence
//! closure to decide equality with uninterpreted functions.
//! Read: Willsey et al. "egg: Fast and Extensible Equality Saturation" (POPL 2021) https://arxiv.org/abs/2004.03082 ;
//! https://egraphs-good.github.io/ ; https://docs.rs/egg/latest/egg/ ; https://herbie.uwplse.org/ ;
//! Cranelift e-graph RFC https://github.com/bytecodealliance/rfcs/blob/main/accepted/cranelift-egraph.md ;
//! Tate et al. "Equality Saturation: A New Approach to Optimization" (title only, not re-read here).
//! TRY NEXT:
//!   - [S] Remove `distrib` from `full_rules()` and run: predict first which demo assertions (Horner, shared factor) still
//!     hold, given that `factor` alone goes in the useful direction, and how the e-graph sizes of `demo_explosion` change.
//!   - [S] In `demo_explosion`, try `match_limit` 10, 100 and 1000: predict the node count after the last iteration for each,
//!     and whether the best cost changes.
//!   - [M] Add a `Div` op with a precondition rule `(/ (* ?a ?b) ?b) => ?a` that only fires when the analysis proves the
//!     constant `?b` is nonzero; update `apply`, `node_data`, `eval` and make the soundness test skip division by zero.
//!   - [M] `extract_dag_greedy` keeps the first child's choice when two children disagree about a shared class. Keep the
//!     cheaper one instead (or try both) and measure how often it now reaches `dag_optimal` in `test_dag_extraction`.
//!   - [A] PROJECT: combine with `ssa_register_allocation`: lower the extracted term to three-address code, count the
//!     registers needed, and make the cost function penalise register pressure instead of operator weight.

// Read the modules in pipeline order: lang (terms, their meaning and their syntax) and rules (patterns and rewrites),
// then egraph (the data structure), ematch (finding rule matches), saturate (the loop), and the two extractors. Then
// checks, which proves every stage.
mod dag; // extraction when shared sub-terms are paid for once: greedy and exhaustive
mod egraph; // e-nodes, e-classes, hash-consing, union-find, the analysis, rebuild
mod ematch; // pattern matching over e-classes, and instantiating a right-hand side
mod extract; // the cheapest tree in a class, and `optimise`: add, saturate, extract
mod lang; // the term language: operators, terms, evaluation, s-expressions
mod rules; // patterns and the rewrite rules
mod saturate; // the saturation loop with a backoff scheduler

pub mod checks;

pub use egraph::{EGraph, Id};
pub use extract::{cost_size, cost_weighted, extract, optimise, term_cost};
pub use lang::{Op, Term, parse_term};
pub use rules::{Rewrite, finite_rules, full_rules};
pub use saturate::{Limits, Report, Stop, run};
