//! RECIPE 846 (database): how database engines are tested: sqllogictest scripts, differential testing, TLP and NoREC, test-case reduction, coverage-guided fuzzing.
//! LEVEL: intermediate
//! Use in: any query engine, rules engine, compiler or optimiser where "what is the right answer?" is expensive to know.   Run: cargo run --release -p cb-consistent-snapshots-sql-logic-tests
//! COMMON USES: the sqllogictest script format from SQLite (adopted in variants by other engines; sqllogictest-rs is a Rust runner), SQLancer
//! (TLP, NoREC, PQS) against production DBMSs, C-Reduce / delta debugging for bug reports, coverage-guided fuzzers (AFL,
//! libFuzzer, SQLsmith-style generators), optimiser-on vs optimiser-off differential tests inside CI.
//!
//! THE ORACLE PROBLEM. A random query is cheap; knowing its correct result is not. Four answers, all implemented here:
//!   1. SCRIPTS (sqllogictest). A human (or a trusted engine) wrote the expected output once. Records are `statement ok`,
//!      `statement error <substring>`, `query <types> <sortmode> [label]`. Row order is unspecified in SQL without ORDER BY, so
//!      the SORT MODE (nosort / rowsort / valuesort) is part of the test. Big results are stored as "N values hashing to H"
//!      once they exceed `hash-threshold` (the real tool hashes with MD5; this one uses FNV-1a to stay std-only).
//!      Queries sharing a LABEL must give the same result.
//!   2. DIFFERENTIAL. Run two implementations (here: a naive nested-loop REFERENCE and an OPTIMISED engine with hash join and
//!      predicate pushdown) and compare multisets. Needs a second engine, and shared bugs are invisible.
//!   3. TLP (ternary logic partitioning, metamorphic: no second engine). In SQL's three-valued logic every row makes a
//!      predicate p exactly one of TRUE, FALSE or NULL, so `WHERE p`, `WHERE NOT p` and `WHERE (p) IS NULL` must partition
//!      the unfiltered result: their bag union equals it.
//!   4. NoREC (non-optimising reference engine construction). `SELECT * ... WHERE p` is a target for the optimiser; the same
//!      p moved into the SELECT list (`SELECT p ...`) has to be evaluated row by row. The row count of the first must equal
//!      the number of TRUEs in the second.
//!
//! THE INJECTED BUGS (switched on with `Bug`), both real classes of optimiser defect:
//!   * PushBelowLeftJoin: pushes a WHERE conjunct about the NULL-supplying side below a LEFT JOIN. That is only legal when
//!     the predicate rejects NULLs (and then the join can become INNER). Done blindly, filtered-out right rows turn into
//!     NULL-padded rows that never get re-checked.
//!   * PushedNullIsTrue: the pushed-down scan filter keeps rows whose predicate is "not FALSE" instead of "TRUE".
//!
//! REDUCTION. A failing case has two tables of rows and a nested predicate. Delta debugging (ddmin) removes chunks of rows
//! while the failure persists, then the predicate is shrunk by replacing a node with one of its children or a simpler leaf.
//! The loop repeats to a fixed point. The failing oracle is the only thing the reducer needs.
//!
//! COVERAGE GUIDANCE. The evaluator and optimiser record FEATURES (operator x parent x truth value, rules fired). A query
//! that reaches a new feature joins the corpus and gets mutated further. This is the AFL idea at the level of query plans.
//! Real systems use compiler edge coverage or query-plan fingerprints (as in "query plan guidance").
//!
//! Read: sqllogictest documentation https://sqlite.org/sqllogictest/doc/trunk/about.wiki
//!       sqllogictest-rs https://github.com/risinglightdb/sqllogictest-rs
//!       SQLancer https://github.com/sqlancer/sqlancer
//!       Rigger, Su, "Finding Bugs in Database Systems via Query Partitioning" (TLP), OOPSLA 2020 (cited by title)
//!       Rigger, Su, "Detecting Optimization Bugs in Database Engines via Non-Optimizing Reference Engine Construction" (NoREC)
//!       https://arxiv.org/abs/2007.08292
//!       Zeller, Hildebrandt, "Simplifying and Isolating Failure-Inducing Input" (delta debugging) (cited by title)
//!
//! TRY NEXT:
//!   - [S] Add `Bug::AndShortCircuitsNull` (NULL AND FALSE returns NULL) to the shared evaluator. Predict which of the three
//!     oracles can see it, then run them. Explain why differential testing cannot.
//!   - [S] Add a `skipif optimised` record to the script and check the runner counts it as skipped for one engine only.
//!   - [M] Extend TLP to `SELECT COUNT(*)`: the three partition counts must add up. Which injected bug does it still catch?
//!   - [M] Teach the reducer to shrink integer literals and cell values toward 0 / NULL and compare repro sizes.
//!   - [A] Project: combine with `datalog_engine_semi_naive`: design a metamorphic relation for stratified Datalog (hint: what
//!     happens to a positive program's output when you add a fact?) and run it on its random programs.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: sql (values and three-valued logic), parser, engine (the reference and the
// optimised engine with its injected bugs), runner (sqllogictest scripts), then the automatic oracles, the reducer
// that shrinks a failing case, and fuzz (coverage-guided mutation).
mod engine; // storage, the reference engine, the optimised engine and its bugs
mod fuzz; // coverage-guided mutation campaigns
mod oracles; // differential, TLP and NoREC
mod parser; // lexer and Pratt parser for the SQL subset
mod reduce; // ddmin over rows, predicate shrinking
mod runner; // the sqllogictest-style script runner and completion mode
mod sql; // values, expressions, three-valued logic, queries

pub mod checks;
mod corpus; // random databases and queries, and the hand-written script
