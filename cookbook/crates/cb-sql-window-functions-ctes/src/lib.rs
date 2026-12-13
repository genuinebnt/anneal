//! RECIPE 724 (database): modern SQL over in-memory tables: window functions, CTEs, recursive CTEs, LATERAL, GROUPING SETS.
//! LEVEL: advanced
//! Use in: SQL engines and analytics layers; anywhere "top-N per group", running totals, graph traversal or subtotals are needed.   Run: cargo run --release -p cb-sql-window-functions-ctes
//! COMMON USES: window operators in PostgreSQL, DuckDB, SQL Server and Snowflake (sort + frame evaluation, segment trees for
//! non-invertible aggregates); WITH [RECURSIVE] for org charts, bill-of-materials and graph reachability (PostgreSQL, SQLite,
//! MySQL 8); LATERAL joins for top-N-per-group; ROLLUP / CUBE / GROUPING SETS for report subtotals in BI tools.
//! Course: CMU 15-445 Lecture 02 (modern SQL: window functions, CTEs, nested queries, lateral joins).
//!
//! WHAT: executors for the constructs, over tables of nullable integers (`Vec<Option<i64>>`, `None` = NULL):
//! * WINDOW FUNCTIONS: ROW_NUMBER, RANK, DENSE_RANK, NTILE, LAG, LEAD, FIRST_VALUE, LAST_VALUE and the aggregates SUM, AVG, MIN,
//!   MAX, COUNT over a FRAME, with PARTITION BY, ORDER BY (ASC/DESC, NULLS FIRST/LAST) and frames `ROWS|RANGE BETWEEN <start> AND
//!   <end>` where a bound is UNBOUNDED PRECEDING, n PRECEDING, CURRENT ROW, n FOLLOWING or UNBOUNDED FOLLOWING.
//! * CTEs: non-recursive `WITH` (evaluated once and materialised vs inlined per reference) and WITH RECURSIVE via SEMI-NAIVE
//!   fixpoint (number series, org chart, transitive closure).
//! * LATERAL / correlated subqueries as a nested-loop with the outer row as parameter, and their decorrelation.
//! * GROUPING SETS, ROLLUP and CUBE with the GROUPING() bitmask.
//!
//! WINDOW ALGORITHM (the standard one): 1. SORT the row ids by (partition keys, order keys); ties keep input order (stable), so
//! ROW_NUMBER is deterministic. 2. Walk the sorted array in runs of equal partition key. 3. Per partition, every row gets a
//! frame [lo, hi) of sorted positions. ROWS frames are position arithmetic. RANGE frames work on ORDER BY VALUES: a row's PEERS
//! are the rows with an equal order key (RANK needs them; CURRENT ROW in RANGE mode means the whole peer group) and
//! `RANGE n PRECEDING` selects rows whose key is within n of the current key: found by binary search on the sorted keys.
//! NULLs form their own peer group at the chosen end; a NULL current row treats offset bounds as CURRENT ROW (PostgreSQL
//! does the same). 4. Evaluate the function over the frame: SUM/COUNT/AVG use PREFIX SUMS (O(1) per row, valid because they
//! are invertible), MIN/MAX use a SEGMENT TREE (O(log n) per row, since max cannot be "un-added" when a row leaves the
//! frame), FIRST/LAST_VALUE are index lookups, ranking functions need only positions and peer boundaries.
//! The naive reference re-derives each frame from the definition by scanning every row of the partition: O(n * frame) or worse.
//! GOTCHA shown in the demo: the DEFAULT frame with ORDER BY is RANGE UNBOUNDED PRECEDING..CURRENT ROW, so LAST_VALUE returns
//! the last PEER, not the last row of the partition, unless the frame is widened to UNBOUNDED FOLLOWING.
//!
//! RECURSIVE CTE: `WITH RECURSIVE t AS (base UNION step(t))` is the least fixpoint of t = base U step(t). NAIVE evaluation
//! re-runs `step` on the whole t each round (cost grows with iterations x |t|). SEMI-NAIVE feeds `step` only the DELTA, the
//! rows that were new in the previous round: for linear recursion (one reference to t, as here) the result is identical and
//! each derived row is expanded exactly once. UNION dedups (so cyclic graphs terminate), UNION ALL keeps duplicates and
//! needs a terminating condition in `step` (a cycle with UNION ALL never ends; the iteration cap reports it).
//!
//! GROUPING SETS: `ROLLUP(a,b)` = sets (a,b), (a), (); `CUBE(a,b)` = all four subsets. Because SUM and COUNT are distributive
//! the sets are derived from ONE pass that groups by all dimensions (the finest set), not by rescanning the table per set.
//! GROUPING(col) bits tell a rolled-up NULL apart from a real NULL value in the data.
//!
//! CHECKS: 500 random tables (NULLs in partition/order/value columns, ties, empty tables, one-row partitions) x random specs
//! (partition/order/direction/NULLS FIRST|LAST, ROWS and RANGE frames incl. offsets) x all 14 window functions: efficient
//! implementation == naive reference. Recursive CTEs are checked against Warshall's closure, a parent-chain depth oracle and
//! naive fixpoint evaluation; LATERAL top-2 == the ROW_NUMBER formulation; decorrelated == correlated; grouping sets == per-set
//! rescans on 200 random tables (incl. NULL dimension values). Timings are printed, never asserted.
//! Read: PostgreSQL window functions https://www.postgresql.org/docs/current/tutorial-window.html   WITH queries https://www.postgresql.org/docs/current/queries-with.html
//!       Efficient Processing of Window Functions in Analytical SQL Queries https://www.vldb.org/pvldb/vol8/p1058-leis.pdf   CMU 15-445 https://15445.courses.cs.cmu.edu/fall2024/

// Reading order: window functions (the spec, the segment tree, the fast operator, the naive reference), then CTEs and
// grouping sets, then the checks. LATERAL lives in the checks: it is a nested loop written out next to its oracle.
pub mod checks;
mod cte; // WITH (materialised or inlined) and WITH RECURSIVE (naive and semi-naive)
mod grouping; // GROUPING SETS, ROLLUP, CUBE and the GROUPING() bits
mod window; // window functions over frames

pub use cte::{Env, Query, with_ctes};
pub use grouping::{grouping_fast, rollup};
pub use window::{Bound, Frame, Mode, OrderKey, WFn, WindowSpec, window_fast, window_naive};

/// A row of nullable integers; `None` is SQL NULL.
pub type Row = Vec<Option<i64>>;
