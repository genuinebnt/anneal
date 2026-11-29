//! RECIPE 815 (compilers): compiling pattern matching: decision trees, backtracking automata, sharing, exhaustiveness and redundancy.
//! LEVEL: intermediate
//! Use in: any compiler or interpreter with `match` on algebraic data, and rule/dispatch tables that must be complete and free of dead rules.   Run: cargo run --release -p cb-pattern-match-compilation-decision-trees
//! COMMON USES: match compilation in ML-family compilers; OCaml's compiler (backtracking automata) and its exhaustiveness/unused-case warnings;
//! rustc, which checks exhaustiveness and usefulness on patterns (crate rustc_pattern_analysis) and lowers `match` to MIR branches.
//! Course: Maranget, "Compiling Pattern Matching to Good Decision Trees" and "Warnings for pattern matching" (the algorithms used here).
//!
//! THE PROBLEM. `match v { p1 if g1 => e1, p2 => e2, ... }` means "the FIRST arm whose pattern matches and whose guard is true". Running that
//! definition literally (`naive_match` below, our oracle) re-inspects the same parts of `v` once per arm. A compiler wants to inspect each part
//! as few times as possible.
//!
//! THE MATRIX. Rows are arms, columns are the places still to inspect (OCCURRENCES, i.e. paths into the scrutinee). Two operations drive
//! everything:
//!   specialise S(c, M): "the first column is known to be constructor c": keep rows that start with c (replace the cell by c's argument
//!     patterns) or with a wildcard (replace by arity(c) wildcards); drop the rest.
//!   default D(M): "it is none of the constructors in the column": keep only wildcard rows and drop the column.
//! DECISION TREE: pick a column in which the first row needs a test, switch on it, specialise per constructor, default for the others, recurse.
//! No place is tested twice on any path (asserted below), but rows can be copied into several branches: size can grow exponentially.
//! WHICH COLUMN matters: heuristics below are first-column, necessity (the column that most rows actually need) and small branching factor.
//! BACKTRACKING AUTOMATON: take the longest prefix of rows that all need a test in the chosen column, switch on it, and if that fails fall
//! through to the compiled remaining rows. Rows are never copied between groups (size stays small), but a place may be tested again.
//! SHARING: hash-consing identical subtrees turns the tree into a DAG, which removes much of the duplication (the DAG is what you would emit
//! as basic blocks with jumps).
//! USEFULNESS. U(P, q) asks: is there a value matched by q and by no row of P? It uses the same two operations. It gives BOTH checks:
//! the match is exhaustive iff U(all rows, _) is false (otherwise it returns a counterexample pattern), and arm i is redundant iff
//! U(rows above i, p_i) is false. A guarded arm covers nothing (the guard may be false), which is exactly what rustc does.
//! RANGES. Integer columns have a huge "constructor set". Split the domain at every range endpoint into disjoint segments; inside one segment
//! every range pattern in the column behaves the same, so one representative case per segment suffices.
//! OR-PATTERNS are expanded into several rows with the same arm, leftmost alternative most significant. That order matters: with a guard, a
//! failing guard must try the NEXT alternative (Rust does this). Pre-expansion is simple but can be exponential (`(a|b, a|b, ...)`).
//! HOW rustc RELATES: rustc checks usefulness on its own pattern representation, then builds MIR in which `match` becomes `SwitchInt`
//! terminators on discriminants and integers plus comparisons for ranges; see the dev guide chapters linked below. We do not claim rustc uses
//! the exact tree construction in this file.
//!
//! Read: Maranget, decision trees http://moscova.inria.fr/~maranget/papers/ml05e-maranget.pdf and warnings
//! http://moscova.inria.fr/~maranget/papers/warn/index.html ; rustc dev guide https://rustc-dev-guide.rust-lang.org/pat-exhaustive-checking.html
//! and https://rustc-dev-guide.rust-lang.org/mir/construction.html ; https://doc.rust-lang.org/nightly/nightly-rustc/rustc_pattern_analysis/index.html
//! TRY NEXT:
//!   - [S] Make guarded rows count as covering in `unguarded_rows`; predict which of the brute-force checks fails first.
//!   - [M] Add the "arity" tie-break (prefer constructors with fewer arguments) as a fourth heuristic and compare node counts.
//!   - [M] Expand or-patterns lazily during specialisation instead of up front; what must you do to keep the guard order?
//!   - [A] Project: emit the DAG as Rust source (`match` + labelled blocks) and compare its instruction count with rustc's for the same match.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: types (the input language) and naive (the oracle), the matrix and its two
// operations, the tree the compilers produce, the compilers, then usefulness (the warnings). Then checks, which
// proves every compiler and both warnings against brute force.
mod compile; // decision trees with four heuristics, and the backtracking automaton
mod matrix; // the clause matrix: specialise, default, integer segments
mod naive; // or-expansion and the naive matcher (the oracle)
mod tree; // the compiled form: run it, measure it, share it
mod types; // types, values, patterns, guards, arms
mod usefulness; // exhaustiveness and redundancy, printing patterns

pub mod checks;
