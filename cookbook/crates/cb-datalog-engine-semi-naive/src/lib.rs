//! RECIPE 842 (database): a Datalog engine: parser, safety checks, stratified negation/aggregation, naive vs semi-naive, indexes, magic sets.
//! LEVEL: advanced
//! Use in: program analysis, access control/policy engines, graph reachability, knowledge graphs, query optimisers (magic sets).   Run: cargo run --release -p cb-datalog-engine-semi-naive
//! COMMON USES: Soufflé (points-to and security analyses over large codebases), Doop (Java pointer analysis), CodeQL and
//! Semmle QL descend from Datalog, Datomic queries, LogicBlox, Differential Datalog, Cozo, Google's Zanzibar-style
//! permission checks as recursive group membership, and magic-set rewriting inside SQL engines for recursive CTEs.
//! Course: CMU 15-721 (recursive queries) and Abiteboul-Hull-Vianu "Foundations of Databases" (the "Alice book").
//!
//! WHAT. Datalog is SQL's recursive cousin: a program is FACTS (`edge(1,2).`) and RULES (`path(X,Z) :- path(X,Y), edge(Y,Z).`);
//! lower-case terms are constants, Capitalised terms are variables; the answer is the least set of facts closed under the rules.
//! This file builds the whole pipeline:
//!   1. PARSER: a tiny lexer plus recursive-descent parser for facts, rules, `not p(..)`, `X != Y`, aggregate heads
//!      `n(X, count(Y))`, and a goal `?- path(1, X).`
//!   2. SAFETY: every head variable and every variable under negation or `!=` must also occur in a POSITIVE body atom, otherwise the
//!      result could be infinite or ill-defined (`p(X) :- not q(X).` is rejected).
//!   3. STRATIFICATION: build the predicate dependency graph; an edge is STRICT when it goes through `not` or an aggregate. If a
//!      strict edge lies on a cycle the program has no clean meaning (`win(X) :- move(X,Y), not win(Y).`) and is rejected.
//!      Otherwise stratum(h) = max over body predicates of stratum(b) + (1 if strict) is computed by relaxation, and strata are
//!      evaluated bottom-up so a negated or aggregated relation is COMPLETE before anyone looks at it.
//!   4. NAIVE evaluation re-applies every rule to the full database until nothing new appears: round k recomputes every fact found
//!      in rounds < k. SEMI-NAIVE keeps a DELTA (the tuples new in the previous round) and, for a rule with recursive body atoms
//!      b_1..b_m, evaluates m variants: variant i joins DELTA at b_i, OLD (full minus delta) at b_j for j<i and FULL for j>i. Every
//!      new derivation uses at least one new tuple, and the OLD/FULL split makes each derivation appear in exactly one variant.
//!      Storage trick: a relation is an append-only Vec, so "delta" and "old" are just index ranges into it.
//!   5. INDEXES: the join plan for each rule variant is chosen greedily (start from the delta atom, then the atom with the most
//!      already-bound columns; filters run as soon as their variables are bound). The bound-column sets of the chosen plan ARE the
//!      indexes the engine builds (hash maps from key columns to ascending tuple positions), so no index is built that no rule uses.
//!   6. AGGREGATION (count/min/max/sum over the DISTINCT values of the aggregate variable per group) is evaluated in a stratum above
//!      its input, once, because aggregates are non-monotonic.
//!   7. MAGIC SETS (lite): for a goal like `path(1,X)` (binding pattern `bf`) rewrite the program so bottom-up evaluation only derives
//!      facts relevant to the goal: each IDB atom gets an ADORNMENT (b/f per argument, propagated left to right through the body),
//!      a `m_p__bf(bound args)` "magic" predicate collects the bindings that are ever asked for, every rule is guarded by its magic
//!      atom, and each IDB body atom spawns a rule that passes bindings sideways to it. Only positive programs are supported.
//!
//! CHECKS. (1) Worked programs with asserted answers: transitive closure with a cycle, same-generation, an Andersen-style points-to
//! analysis, group-inheritance access control with deny rules and `count`, `min` plus a join on the min. (2) Rejection of
//! unstratifiable, unsafe and arity-inconsistent programs, plus 100 random rings that are rejected iff they contain a negative edge.
//! (3) 500 random programs (recursion, negation, `!=`, constants, aggregates) where NAIVE == SEMI-NAIVE == a brute-force oracle that
//! enumerates every variable assignment over the active domain, and magic-set answers equal the filtered full answers for the goals
//! that rewrite. (4) Work counters (tuples fetched through indexes) show the semi-naive saving, asserted on a long chain.
//! Read: Ceri, Gottlob, Tanca, "What you always wanted to know about Datalog (and never dared to ask)" (cited by title; no URL checked)
//!       Bancilhon, Maier, Sagiv, Ullman, "Magic Sets and Other Strange Ways to Implement Logic Programs" (cited by title)
//!       Soufflé documentation https://souffle-lang.github.io/
//!
//! TRY NEXT:
//!   - [S] Make `Step`s for negated atoms use an index too (`StepKind::Neg` currently probes the hash set); show the work counter does not change and say why.
//!   - [S] Predict which of `path(X,Z) :- path(X,Y), edge(Y,Z)` (linear) or `path(X,Z) :- path(X,Y), path(Y,Z)` (non-linear) needs fewer
//!     rounds on the 80-node chain, then measure `Stats::iterations` and `Stats::work` for both modes.
//!   - [M] Add arithmetic builtins (`Z = X + Y`, `X < Y`) as new `Lit` variants with the same safety rule, then write shortest-path with `min`.
//!   - [M] Port: write a Zanzibar-style authorisation check (`check(User, Object, Relation)` with userset rewrites) and query it with
//!     `magic_rewrite` for one user; compare derived-fact counts with and without the rewrite.
//!   - [A] Replace the Jacobi-style round (insert at end of round) with Gauss-Seidel (insert immediately) and prove by test it still equals the oracle in fewer rounds.
//!   - [A] Project: combine with `incremental_view_maintenance_dbsp` (its `IncTc` delta idea) and `query_rewrite_rules_magic_sets` to build an
//!     incremental Datalog that applies fact deletions without recomputing the stratum.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: program (the data model), parser (text to a program, plus the safety check),
// stratify, relation (storage and indexes), plan (join order per rule variant), eval (naive and semi-naive), and
// magic (the goal-directed rewrite).
mod eval; // stages 4 and 6: naive and semi-naive evaluation, aggregates
mod magic; // stage 7: the magic-set rewrite for a goal
mod parser; // stages 1 and 2: lexer, parser, safety check
mod plan; // stage 5: greedy join plans, which pick the indexes
mod program; // values, terms, atoms, literals, rules, programs
mod relation; // append-only relations with hash indexes
mod stratify; // stage 3: strict edges, cycles, strata

pub mod checks;
mod corpus; // the random program generator and the worked programs
