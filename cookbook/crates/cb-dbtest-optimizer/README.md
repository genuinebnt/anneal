# cb-dbtest-optimizer

How to test a query optimizer. The system under test is `cb-query-optimizer` (statistics, rewrite rules, access paths, join algorithms,
a bushy join-order search). One small change was made to it: `Plan::estimated_rows` and `Plan::estimated_cost`, two getters, so a
test outside the crate can compare an estimate with the truth.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-optimizer -- --nocapture     # prints the q-errors
UPDATE_EXPECTED=1 cargo test --release -p cb-dbtest-optimizer --test plans   # rewrite tests/plans.out, then READ the diff
```

## Reading order

| File | What it teaches |
|---|---|
| `src/oracle.rs` | The brute-force answer: cross product, filter, project. Independent of every optimizer idea. |
| `src/world.rs` | A random database (NULLs, dangling foreign keys, skew) and random join queries, with a chosen set of indexes. |
| `tests/equivalence.rs` | Correctness and invariance: answers equal the oracle, and do not depend on indexes or the FROM order. |
| `tests/estimates.rs` | Quality: q-error bounds, the independence assumption as a characterization test, index monotonicity. |
| `tests/plans.rs`, `tests/plans.out` | Plan stability: the whole EXPLAIN as a golden file. |

## Three promises, three kinds of test

### Correctness: the plan means the query

An optimizer may reorder joins, push filters down, choose a hash join over a merge join, replace a scan by an index. All of that must
leave the answer unchanged. The oracle is the definition of SQL: the cross product of the tables, filtered, projected. It is quadratic or
worse and that is fine: tables have 12 rows. Check three things about the generator, because a weak generator makes this test pass for the
wrong reason:

- **Answers must be non-empty.** If every query returns no rows, the plan and the oracle trivially agree. The test counts non-empty
  answers (it asserts more than a third).
- **NULL joins.** Some joins are on the nullable column `v` on both sides, so `NULL = NULL` must not match. Without them, no test here can
  tell if the hash join keeps NULL keys. (See the mutation table.)
- **Indexes must be reachable.** On 12-row tables a sequential scan is always cheapest, so an index code path never runs. A second test
  uses 1,200-row tables with selective predicates and asserts that plans did use `IndexScan` (more than 20 of them), still checking
  answers against the oracle, with ranges that end exactly on a key (an off-by-one in a range scan lives there).

### Invariance: facts that must not change the answer

Two metamorphic relations, needing no oracle at all: the same query on the same data under four physical designs (no index, index on `k`,
on `fk`, on every column) returns the same rows; and listing the tables of a query in a different order returns the same rows. These
catch bugs where an access path is wrong only when it is chosen.

### Quality: bounds, not equalities

An estimate cannot be exact. The right statistic is the **q-error**, `max(est/actual, actual/est)`: symmetric, scale-free, and what the join
ordering literature uses. The tests assert:

- single-column filters (`=`, `<`, `>=` against six literals, 20 random tables): worst q-error under 4 (this run: exactly 2.0);
- foreign-key joins: median q-error under 3 (this run: 1.10);
- **an index never raises the estimated cost** of the best plan (monotonicity, 30 seeds x 15 queries).

### A characterization test of a known limit

The optimizer multiplies selectivities as if predicates were independent. Write one condition twice (`v = 0 AND v + 0 = 0`): the true
answer is the same rows, the estimate drops (this run: estimate 60, actual 182). The test asserts the drop, so the day someone teaches the
optimizer about correlation, the test fails on purpose and you change it. Leis et al. (VLDB 2015) is the paper on how bad this gets on
real data; this is its smallest instance.

### Plan stability: the golden EXPLAIN

`plans.out` holds the EXPLAIN of three queries under two designs on a fixed database. It shows, for instance, that with an index on `k` the
point lookup becomes `IndexScan t1.k [7..7]` (cost 16.0 against 91.2 for a scan and a filter), and that the join queries do not use the
index at all at this size. A plan change is not necessarily a bug: the test says "this is intentional" by regenerating the file, and the
diff is the review. `planning_is_deterministic` plans everything twice: a hash map's iteration order leaking into a plan is a classic
source of plans that change between runs.

## Break it yourself (mutation results)

| Change | Where | Caught by |
|---|---|---|
| Index range scan excludes its upper bound | `exec.rs` | `index_paths_agree_with_the_oracle_on_tables_big_enough_to_use_them` only. Before that test existed, **it survived**: no plan ever used an index. |
| `<>` evaluated as `<` | `expr.rs` | `optimized_plans_return_the_brute_force_answer` |
| Hash join lets NULL keys match (probe side) | `exec.rs` | **survived** |
| Hash join builds NULL keys (build side) | `exec.rs` | **survived** |
| **Both** NULL guards removed | `exec.rs` | `optimized_plans_return_the_brute_force_answer` |

The last three rows are the lesson of an *equivalent mutant*: the join drops NULL keys twice (when building and when probing), so removing
either guard changes nothing observable. A surviving mutant is not always a missing test; here it is defence in depth. The check is to
remove both, and the generator's `v = v` joins make that visible.

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| Brute-force oracle | SQLancer's non-optimizing reference (NoREC); SQLsmith plus a second engine. |
| Invariance under physical design | Running one workload with `enable_seqscan`, `enable_hashjoin`, `enable_indexscan` toggled and comparing results (PostgreSQL planner GUCs). |
| Golden EXPLAIN | PostgreSQL's regression tests use `EXPLAIN (COSTS OFF)` so the plan shape is stable across platforms. |
| q-error | Moerkotte et al.; the Join Order Benchmark of Leis et al. reports it per query. |
| Plan stability across versions | Production systems pin plans (Oracle SQL plan baselines, SQL Server Query Store) because upgrades change them. |

## Questions you should now be able to answer

1. What are the three promises of an optimizer, and which are exact?
2. Why must a generator for equivalence tests return non-empty answers a good fraction of the time?
3. Why does a 12-row table never test index code, and how do you fix that without making the oracle too slow?
4. Define q-error. Why not use the relative error `|est - actual| / actual`?
5. What does a characterization test of the independence assumption protect?
6. Why does `COSTS OFF` exist in the PostgreSQL regression tests, and what is the price of leaving costs in a golden file?
7. What is an equivalent mutant, and what did removing both NULL guards show?

## What this does not do

- No cost-model calibration against measured time: `cb-optimizer-calibration` does that.
- Only inner joins and conjunctive predicates with `OR` and `IN` inside; the optimizer has no outer joins, subqueries or aggregation.
- The oracle is quadratic to quartic in table sizes: it cannot test plans on realistic data. For that, use the differential and
  metamorphic oracles of `cb-dbtest-execution` against a real engine.
