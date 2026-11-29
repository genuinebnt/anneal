//! RECIPE 752 (database): subquery unnesting and decorrelation with dependent joins (correlated scalar/EXISTS/IN/ANY/ALL/LATERAL -> joins).
//! LEVEL: advanced
//! Use in: SQL planners and query rewriters, understanding why `NOT IN` and `COUNT(*)` subqueries are special, EXPLAIN reading.   Run: cargo run --release -p cb-subquery-unnesting-decorrelation
//! COMMON USES: HyPer/Umbra (the Neumann-Kemper dependent-join algorithm this file follows), PostgreSQL (pulls up EXISTS/IN into semi/anti joins, keeps
//!   other correlated subqueries as re-executed SubPlans), SQL Server (apply operators + "orthogonal optimization of subqueries"), Apache Calcite
//!   (SubQueryRemoveRule + decorrelator), Spark Catalyst (RewriteCorrelatedScalarSubquery, RewritePredicateSubquery), DuckDB (dependent joins flattened
//!   like in the paper); also any DSL compiler that lowers "for each row run a nested query" to set-at-a-time operators.
//! Course: CMU 15-799 Query Optimization (Spring 2025), lecture 11 (Unnesting Queries)
//!
//! WHAT: a mini algebra (Scan, Select, Project, Join{inner,left,semi,anti}, Aggregate, Union, Distinct) with three-valued logic (NULL = `None`) and a
//! DEPENDENT JOIN operator `DepJoin{kind, L, X}`: for every row l of L, evaluate X with the columns of l visible as `$j` (outer references) and combine.
//! SQL subqueries are translated mechanically to dependent joins:
//!   scalar subquery (WHERE or SELECT list)  -> DepJoin(inner) of L with a scalar aggregate       EXISTS / NOT EXISTS -> DepJoin(semi / anti)
//!   x IN / NOT IN / op ANY / op ALL         -> DepJoin(inner) with a scalar BOOL_OR / BOOL_AND over the tri-valued comparison `x op d`
//!   LATERAL / LEFT JOIN LATERAL             -> DepJoin(inner / left)
//! Two evaluators exist: NAIVE (the executor re-runs X once per outer row: the nested-loop semantics that DEFINES the meaning of the query) and
//! UNNESTED (the dependent joins are removed by the rewrite below, then ordinary hash/nested-loop joins run).
//!
//! HOW (Neumann & Kemper, "Unnesting Arbitrary Queries"): let `cols` be the outer columns X actually references. Build the DOMAIN
//! `D = DISTINCT pi_cols(L)`: duplicate-eliminated bindings, so a correlated predicate is evaluated once per DISTINCT binding, not once per row.
//! Then `pd(D, X)` pushes the dependent join down through X until the correlation disappears; its output is `[D cols | X cols]`, i.e. every result
//! row remembers which binding produced it. The result joins back to L with NULL-SAFE equality (`IS NOT DISTINCT FROM`) on the binding, because an
//! outer value may itself be NULL and must still find its own sub-result. Push-down rules (k = |cols|):
//!   X not correlated              pd = D x X (cross product, becomes an equi-join once the parent Select is merged)
//!   Select(p, Y)                  Select(p', pd(Y))       (outer refs in p become D columns; local columns shift by k)
//!   Project(es, Y)                Project(D cols ++ es', pd(Y))
//!   Join(Y, Z)                    pd(Y) JOIN pd(Z) on p' AND D-equality, then drop the duplicated D (both sides carry the binding)
//!   Aggregate(g, f, Y)            Aggregate(D cols ++ g, f', pd(Y))   -- grouping by the binding keeps bindings apart
//!   Union(Y, Z) / Distinct(Y)     Union(pd(Y), pd(Z)) / Distinct(pd(Y))
//! THE COUNT BUG (Kim 1982, Ganski & Wong 1987): a SCALAR aggregate over an empty set still returns a row (COUNT = 0, BOOL_AND = true, SUM = NULL),
//! but after pushing the aggregate below the join GROUP BY the binding simply has NO group when no inner row matched, so an inner join with L loses
//! the outer row (e.g. `WHERE 0 = (SELECT COUNT(*) ...)` returns nothing). The fix implemented here: LEFT OUTER join D with the grouped result and
//! replace a missing group by the aggregate's value over the empty set (`CASE WHEN marker IS NULL THEN agg(empty) ELSE agg END`; the marker is an
//! extra COUNT(*) column, so a genuine NULL aggregate (SUM of NULLs) is not confused with a missing group). `Decorrelator::count_fix = false` turns the
//! fix off, and the checks below prove that this variant really returns wrong answers.
//! NOT IN PITFALL: `x NOT IN (S)` is TRUE only if x differs from EVERY element; one NULL in S makes it UNKNOWN (row dropped) and `NOT IN (empty)` is
//! TRUE. The tempting rewrite `NOT EXISTS (... WHERE d = x)` treats UNKNOWN as TRUE and is WRONG whenever S contains NULL; here NOT IN is evaluated as
//! BOOL_AND over `x <> d` with full three-valued logic, so it is correct, and a check shows the naive anti-join rewrite differs.
//!
//! WHY unnest: nested-loop re-execution costs |L| x cost(X); the unnested plan evaluates X once for all distinct bindings with hash joins, and
//! lets the join orderer treat the former subquery like any other relation. Not every subquery is worth unnesting (a tiny L with an indexed X is
//! best left correlated), which is why real systems keep both strategies.
//!
//! CHECKS (asserts): 600 random (database, query) pairs over all 10 query shapes (NULLs, duplicates, empty tables, correlated equality/inequality,
//! UNION and self-join bodies): unnested result multiset == naive result multiset and no DepJoin survives; classic COUNT-bug and NOT-IN-with-NULL
//! cases; the count-bug-disabled variant and the NOT-EXISTS rewrite of NOT IN are shown to be wrong; on a scaled database the unnested plans process
//! fewer rows than naive re-execution (counts printed; timings are never asserted).
//! Read: CMU 15-799 Spring 2025 lecture 11 papers: "Unnesting Arbitrary Queries" (Neumann, Kemper, BTW 2015)
//!       https://15799.courses.cs.cmu.edu/spring2025/papers/11-unnesting/neumann-btw2015.pdf
//!       and "Improving Unnesting of Complex Queries" (Neumann, BTW 2025) https://15799.courses.cs.cmu.edu/spring2025/papers/11-unnesting/neumann-btw2025.pdf
//!       Schedule https://15799.courses.cs.cmu.edu/spring2025/schedule.html

// Read the modules in this order: expr (values, three-valued logic, aggregates), plan (the algebra and the dependent
// join), exec (the executor that counts rows), decorrelate (the unnesting rewrite) and shapes (SQL subqueries as naive
// dependent-join plans). Each one uses only the modules before it.
mod decorrelate; // DepJoin -> joins over the distinct domain, with the COUNT-bug fix
mod exec; // the row-counting executor; DepJoin re-runs its right side per outer row
mod expr; // values, expressions with three-valued logic, aggregates
mod plan; // the plan algebra, outer references, EXPLAIN
mod shapes; // scalar, EXISTS, IN, NOT IN, ANY, ALL, LATERAL -> naive plans

pub mod checks;
