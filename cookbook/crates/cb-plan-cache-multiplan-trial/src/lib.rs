//! RECIPE 765 (database): plan cache, plan baselines, MongoDB-style multi-plan trial, UDF optimisation and hints.
//! LEVEL: advanced
//! Use in: query engines with prepared/ad-hoc statement caches, plan-regression tooling, document databases, engines with user-defined functions.   Run: cargo run --release -p cb-plan-cache-multiplan-trial
//! COMMON USES: PostgreSQL / MySQL / SQL Server statement-plan caches keyed by normalised text (literals replaced by parameters), SQL Server Query Store
//! plan forcing and automatic plan correction, Oracle SQL plan baselines and SQL profiles, MongoDB's plan cache with a multi-planner trial
//! (candidate plans race for a bounded number of works; the winner is cached and evicted when it later underperforms), optimizer hints
//! (`INDEX`, `LEADING`, `USE_HASH`) in Oracle, MySQL and SQL Server, inlining of scalar UDFs (Froid in SQL Server 2019) and batching of
//! UDF calls in analytics engines.
//! Course: CMU 15-799 Query Optimization (Spring 2025), lectures 19-23 (UDF optimizations; Calcite, Orca, MongoDB and Fabric implementations)
//!
//! WHAT: the production plumbing around an optimizer, on a two-table engine whose executor counts work units (sequential row 1, index entry fetch 4,
//! index descent 2, hash build 1.5 per row, probe 1, UDF call 20). Every number below is EXECUTED work.
//! * PLAN CACHE: statements are normalised (literals -> `?`, conjuncts sorted, IN lists collapsed) into a fingerprint; the cache maps fingerprint ->
//!   plan optimised for the FIRST literals seen ("parameter sniffing"). Entries record the schema and statistics version of the tables they read, and are
//!   invalidated exactly when one of those changes (create/drop index, ANALYZE), not when an unrelated table changes.
//! * PLAN BASELINES: after a statistics refresh the next plan may be WORSE than the previous one (a refresh from a biased sample is simulated). On
//!   the first execution after invalidation the engine runs the candidate and the previous (baseline) plan, keeps the cheaper, and counts rollbacks.
//! * MULTI-PLAN TRIAL (MongoDB): candidate plans (collection scan, each usable index) run interleaved in quanta of work; the first to produce
//!   100 results or reach EOF wins; if the budget (29% of the collection) runs out, the best results-per-work (or progress) wins. The winner
//!   continues where it stopped, so no work is repeated. No statistics are consulted, so a bad ANALYZE cannot mislead it.
//! * UDF OPTIMISATION: a pure scalar UDF is (1) called opaquely per row, (2) INLINED by substituting the argument into the body and constant
//!   folding (same semantics, no call overhead), (3) evaluated in batches of 1024 (amortised call overhead) or (4) memoised by argument value;
//!   the cost model carries a per-call COST ANNOTATION so that conjuncts are ordered by rank (1 - sel) / cost and the expensive UDF runs last.
//! * HINTS: `/*+ SEQ */`, `/*+ INDEX(col) */`, `/*+ BUILD(u) */` override the cost-based choice (and are part of the fingerprint); an impossible hint
//!   falls back to the optimizer instead of failing.
//!
//! WHY: optimisation is expensive, plans are reused, and statistics change; the engineering question is when a reused plan stops being valid and how to
//! notice a regression. A trial trades a bounded amount of duplicate work for independence from estimates.
//!
//! CHECKS (asserted): fingerprints equal for literal/conjunct-order variants and differ otherwise; cached execution equals fresh optimisation on 300 random queries;
//! scripted scenarios invalidate exactly the dependent entries; baselines never cost more than plain caching over a bad-ANALYZE window and
//! roll back at least once; the trial's work stays within 3x of the hindsight-best plan on average over 500 workloads and beats the stale-statistics
//! cost-based plans in total; every UDF strategy returns identical results, inlining equals calling on 300 random UDF bodies; hints change the plan, not the answer.
//! Read: Implementation: MongoDB / Calcite / Orca / Fabric, CMU 15-799 lectures 19-23 https://15799.courses.cs.cmu.edu/spring2025/schedule.html
//!       First Past the Post: Evaluating Query Optimization in MongoDB (Tao et al., ADC 2024)
//!       ROME: Robust Query Optimization via Parallel Multi-Plan Execution (Wei et al., SIGMOD 2024)
//!       Froid: Optimization of Imperative Programs in a Relational Database (Ramachandra et al., VLDB 2017)
//!       Dear User-Defined Functions, Inlining isn't working out so great for us. Let's try batching to make our relationship work. (Franz et al., CIDR 2024)
//!       PostgreSQL PREPARE https://www.postgresql.org/docs/current/sql-prepare.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: catalog (tables, indexes, statistics, versions), query (SQL text and the
// fingerprint), optimizer (the cost-based choice and the executor that counts work), then the plumbing around it:
// cache, trial and udf. The checks, one file per section of the report, live under checks/.
mod cache; // fingerprint -> plan, invalidated by schema and statistics versions
mod catalog; // tables T and U, sorted indexes, sampled statistics, ANALYZE
mod optimizer; // access path and build side from statistics and hints; execution with work units
mod query; // predicates, hints, SQL text, fingerprints
mod trial; // the MongoDB-style multi-plan race
mod udf; // UDF bodies, inlining and constant folding, four call strategies

pub mod checks;
