//! RECIPE 826 (compilers): unification, term rewriting + Knuth-Bendix completion, a Prolog engine, miniKanren and Datalog.
//! LEVEL: advanced
//! Use in: type checkers, theorem provers, rule engines, query languages and program synthesis: everything that solves equations between terms.   Run: cargo run --release -p cb-term-rewriting-unification-logic-programming
//! COMMON USES: Hindley-Milner type inference (unification is its core, see hindley_milner_inference), Rust's trait solver (chalk and the next-gen
//! solver are Prolog-style resolution over trait goals), SWI-Prolog and Scryer, core.logic / miniKanren (relational programming and program synthesis),
//! Datalog engines (Soufflé, Datomic queries, the Rust-borrow-checker prototype Polonius, CodeQL-style code analysis), theorem provers such as
//! Vampire/E (completion and superposition), and compiler rewrite systems (peephole rules, Cranelift ISLE, egg's e-graphs; see egraph_equality_saturation).
//! Course: Baader and Nipkow "Term Rewriting and All That"; Friedman, Byrd, Kiselyov "The Reasoned Schemer".
//!
//! WHAT IS IN HERE.
//!  1. UNIFICATION three ways: Robinson (recursive, with occurs check), Martelli-Montanari (a set of equations transformed by delete / decompose /
//!     conflict / swap / eliminate / occurs-check rules) and the near-linear union-find version (merge the classes BEFORE recursing into children, so
//!     shared subterms are visited once; cyclic structures are rejected by a final acyclicity check). Verified: all three agree on solvability and give
//!     alpha-equivalent unified terms, and the result is a MOST GENERAL unifier: sigma is idempotent, sigma(s) = sigma(t), and for every ground unifier theta
//!     (brute force over all assignments of 8 small ground terms) theta(sigma(x)) = theta(x) for every variable x, which is exactly "theta = theta o sigma".
//!  2. TERM REWRITING: matching, innermost normalisation, a lexicographic path order (LPO) to PROVE termination of an oriented rule, critical pairs (unify a
//!     left-hand side with a non-variable subterm of another), and KNUTH-BENDIX COMPLETION: orient equations with the order, add critical pairs, interreduce.
//!     Fed the three group axioms (e*x = x, i(x)*x = e, (x*y)*z = x*(y*z)) it produces the famous ten-rule convergent system (checked against the known list).
//!     The result decides the equational theory: normal forms are checked against a concrete group (S3) on random terms, and commutativity, which cannot be
//!     oriented by any term order, is reported as a failure of completion (that is why AC-completion exists).
//!  3. A PROLOG ENGINE: Horn clauses, SLD resolution with backtracking over an explicit binding trail, cut (a cut barrier id travels up as a return value),
//!     `\+`, `is`, comparisons. Verified against brute-force oracles on 500 random programs (path counting on random DAGs, append/member/reverse/permutation/max on random lists).
//!  4. miniKANREN (microKanren core): goals are functions from states to streams, `disj` INTERLEAVES (fair search), relations run in any direction.
//!     `appendo` forwards and backwards, Peano `addo`/`mulo` (factoring 12 by running multiplication backwards), cross-checked against the Prolog engine, plus a
//!     small program-synthesis demo: find an expression with a relational evaluator from input/output examples.
//!  5. DATALOG: bottom-up naive vs semi-naive evaluation, which TERMINATES on cyclic graphs where top-down SLD loops, verified against Floyd-Warshall.
//! Top-down (Prolog) answers "what is X for this goal?" and can diverge; bottom-up (Datalog) computes the whole least model and always terminates (no function symbols).
//!
//! Read: Baader and Nipkow, Term Rewriting and All That (title only); Knuth and Bendix, "Simple Word Problems in Universal Algebras" (1970, title only);
//! Martelli and Montanari, "An Efficient Unification Algorithm" (1982, title only); Byrd, "Relational programming in miniKanren" (title only);
//! Friedman et al., "microKanren: A Minimal Functional Core for Relational Programming" (title only); miniKanren http://minikanren.org/ ;
//! https://en.wikipedia.org/wiki/Unification_(computer_science) ; https://en.wikipedia.org/wiki/Knuth%E2%80%93Bendix_completion_algorithm ;
//! https://en.wikipedia.org/wiki/Datalog ; https://en.wikipedia.org/wiki/SLD_resolution
//! TRY NEXT:
//!   - [S] Remove the occurs check from `unify_r` and run the `x = f(x)` case through `apply_full`: predict what happens, then guard `resolve` against cycles.
//!   - [S] Add `mul(X,e) = X` as a fourth input equation to `complete` and check that the final rule set is unchanged (it should be redundant); then try the order `e > mul > i` and report whether completion still terminates.
//!   - [M] Experiment: in `semi_naive` count `work` versus `naive` as the chain graph grows from 10 to 200 nodes; predict the asymptotic ratio before running.
//!   - [M] Port: encode a tiny Rust trait solver (`impl Display for Vec<T> where T: Display`) as Horn clauses and query "which types implement Display?" with `run_query`.
//!   - [A] Project: use the union-find unifier from section 1 to build the type inferencer of `hindley_milner_inference`, or feed critical-pair completion results into `egraph_equality_saturation` as rewrite rules and compare how far each gets on the group axioms.

// The header above is the old example file's, word for word; its numbered list runs on into the next paragraph.
#![allow(clippy::doc_lazy_continuation)]

// Read the modules in section order: terms and parser (the shared data type and its reader), then one module per
// section: unify (1), rewrite (2), prolog (3), kanren (4) and datalog (5). Each section uses only the ones before it.
mod datalog; // 5. bottom-up evaluation, naive and semi-naive
mod kanren; // 4. microKanren: goals as streams, fair interleaving
mod parser; // read terms, clauses, queries and rules
mod prolog; // 3. SLD resolution with cut, negation and arithmetic
mod rewrite; // 2. matching, LPO, critical pairs, Knuth-Bendix completion
mod terms; // the term type, builders and printing
mod unify; // 1. Robinson, Martelli-Montanari and union-find unification

pub mod checks;

/// The stack the checks expect (reserved, not used up front): the SLD engine and the unifiers recurse deeply.
pub const CHECK_STACK: usize = 512 << 20;

/// Runs `f` on a thread with [`CHECK_STACK`] bytes of stack and returns what it returns. A panic in `f` (a failed
/// check) is passed on to the caller.
pub fn on_big_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let h = std::thread::Builder::new()
        .stack_size(CHECK_STACK)
        .spawn(f)
        .expect("spawn the check thread");
    match h.join() {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
