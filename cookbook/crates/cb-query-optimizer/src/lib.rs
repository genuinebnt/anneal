//! CAPSTONE 08 (database): a cost-based query optimizer in miniature: statistics -> cardinality estimates -> rewrite rules -> physical costing -> join ordering -> Volcano execution.
//! LEVEL: capstone
//! Use in: understanding EXPLAIN output, why a planner picks a bad plan, building a planner for an embedded engine or a DSL.   Run: cargo run --release -p cb-query-optimizer
//!
//! WHAT: the pipeline every cost-based optimizer shares, in one standalone file (std only, seeded xorshift, deterministic):
//!   1 CATALOG + STATISTICS   row counts, NDV, min/max, null fraction, equi-height histograms, most-common-values (MCV) from generated data.
//!   2 CARDINALITY ESTIMATION selectivity for = < range IN AND(independence) OR(inclusion-exclusion), join sel 1/max(ndv); compared with TRUE counts (q-error).
//!   3 LOGICAL PLAN + RULES   a rule engine run to a FIXPOINT: constant folding, conjunction splitting, predicate pushdown, join extraction, projection pruning.
//!   4 PHYSICAL + COST MODEL  SeqScan / IndexScan / NestedLoop / HashJoin / SortMergeJoin(+Sort), cost = io pages + cpu per tuple, interesting orders.
//!   5 JOIN ORDERING          Selinger DP over bitmask subsets (left-deep and bushy, no cross products unless forced) + greedy GOO heuristic.
//!   6 EXPLAIN                plan tree with estimated rows and cost per node.   7 EXECUTION   Volcano iterators (`next()`), so plans really run.
//! COST MODEL (all in "page fetch" units): 100 rows/page; sequential page 1.0; random page 4.0; per-tuple CPU 0.01; per-predicate/compare CPU 0.0025;
//!   hash build 0.02/row, probe 0.01/row; sort n*log2(n)*0.005. NestedLoop materialises the inner side once (so inner cost is paid once, compares are l*r).
//! WHY ESTIMATES BREAK: independence (correlated columns multiply selectivities that should not be multiplied), skew (1/ndv assumes uniformity),
//!   and stale or coarse statistics. The demo prints those q-errors on purpose.
//! INTERESTING ORDERS: a sorted input (IndexScan key order, or a MergeJoin output) lets a later SortMergeJoin skip its Sort, so the DP keeps the
//!   cheapest plan PER OUTPUT ORDER for each subset, not just the cheapest overall (Selinger's key insight).
//! NOT IMPLEMENTED: a Cascades memo (groups of equivalent expressions + transformation/implementation rules + top-down search with pruning). The DP
//!   here is the bottom-up ancestor; Cascades generalises it so new rules plug in without rewriting the search.
//! VERIFICATION (asserts): (a) DP == brute force over all join trees (n<=5); (b) optimised == naive results over 200 random queries; (c) on those
//!   non-empty tables the first rule batch never raises estimated cost; (d) greedy >= DP; (e) q-error bounded on uniform data, large on correlated data;
//!   (f) IndexScan vs SeqScan choice; (g) hash build is smaller side; (h) regressions: NULL, the ends of i64, folding (differential, with NULL in IN lists and numbers under AND/OR),
//!   empty tables, refused queries, EXPLAIN brackets.
//! LIMITS: projection pruning is demonstrated but `optimize` does not use it (this cost model charges CPU for each added Project, so it can raise the
//!   estimate). Pushing a filter below a join with an EMPTY side can raise the estimate too. Join selectivity ignores NULL fractions. The brute-force
//!   check shares the cost functions and the keep-per-order pruning with the DP, so it checks the enumeration, not those. Index fetches are capped at the
//!   table's page count, which flatters an unclustered index. At most 12 tables per query, table ids below 32, no self-joins, no depth limit on expressions.
//! COMMON USES: PostgreSQL's planner (Selinger-style DP, histograms + MCV lists, `EXPLAIN`), Apache Spark Catalyst and Apache DataFusion (rule batches run to
//!   fixpoint, predicate pushdown, projection pruning, cost-based join reorder), CockroachDB and the Volcano/Cascades papers (memo + rules); also
//!   index advisors, "why is my query slow" tooling and what-if planners.
//! Read: https://15445.courses.cs.cmu.edu/ and https://github.com/apache/datafusion and the paper "Access Path Selection in a Relational Database Management System" (Selinger et al., 1979)

// Read the modules in pipeline order: util, catalog and expr (what everything else is built from), estimate (stage 2),
// data (the tables to plan over), logical and rules (stage 3), physical (stage 4), join_graph and join_order (stage 5,
// where `optimize` lives), explain (stage 6) and exec (stage 7). Then demo, which tours the stages on a small shop, and
// checks, which proves them.
mod catalog; // 1: tables, columns and the statistics ANALYZE collects
mod data; // building tables (with statistics and indexes), the shop, random databases
mod estimate; // 2: selectivity and cardinality, q-error
mod exec; // 7: Volcano iterators, so a plan really runs
mod explain; // 6: plans and expressions as text
mod expr; // expressions, NULL-aware evaluation
mod join_graph; // 5a: base tables, join edges, the search context
mod join_order; // 5b: DP, greedy, and the whole pipeline `optimize`
mod logical; // 3a: the logical plan and the naive plan of a query
mod physical; // 4: physical operators, the cost model, interesting orders
mod rules; // 3b: rewrite rules to a fixpoint
mod util; // NULL, rows, a seeded RNG, a Zipf sampler

pub mod checks;
pub mod demo;

pub use catalog::{Catalog, ColRef};
pub use data::{Db, TableSpec, make_db, spec};
pub use exec::run;
pub use explain::explained;
pub use expr::{BinOp, Expr, and2, bin, col, or2};
pub use join_order::optimize;
pub use logical::Query;
pub use physical::Plan;
pub use util::{NULL, Row};
