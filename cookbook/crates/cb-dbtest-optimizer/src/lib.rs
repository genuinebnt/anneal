//! RECIPE 4204 (database testing): testing a query optimizer: plans must be equivalent, stable and not absurdly wrong.
//! LEVEL: advanced
//! Use in: any planner you write; the three promises an optimizer makes and the cheapest test of each.
//!
//! WHAT: an optimizer promises (1) CORRECTNESS: whatever plan it picks returns the same rows as the query's meaning; (2) INVARIANCE:
//! facts about physical design (an index exists, tables are listed in another order) change the plan and never the answer;
//! (3) QUALITY: its estimates are in the right region of the truth and its plans do not change by accident. The first two are
//! exact, so they are tests. The third is statistical, so it is measured against a bound or pinned in a golden file.
//!
//! HOW: `world` builds a random database and a random query. `oracle` answers the query by brute force: the cross product of
//! the tables, filtered by the predicate, projected. It is too slow for real data and impossible to get wrong in a clever way.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-optimizer`.
//!
//! Read: https://www.vldb.org/pvldb/vol9/p204-leis.pdf (Leis et al., "How Good Are Query Optimizers, Really?": q-error and the
//! independence assumption), https://www.postgresql.org/docs/current/regress.html (PostgreSQL regression tests print EXPLAIN
//! output with COSTS OFF so plans are stable) and https://dl.acm.org/doi/10.1145/3299869.3300081 (SQLsmith-style
//! generators; from memory, UNVERIFIED)

pub mod oracle;
pub mod world;
