# cb-cardinality-estimation-lab

A lab for cardinality estimation. A seeded generator builds six tables of an IMDB-like schema, with the skew and
correlations that break textbook estimators. Five estimators then guess the size of random join queries:
independence, histogram join, wander join, Fast-AGMS sketches and a learned ridge regression. The lab scores them by
q-error, then by the regret of the join order each one picks.

This was once a single 1,010-line example file. It is now a crate, with one module for each estimator, so you can
read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
the data does to each estimator, why errors matter for plans, and what is asserted.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cardinality-estimation-lab   # run every check and print the q-error and regret tables
cargo test --release -p cb-cardinality-estimation-lab  # the same checks, one test each, plus unit tests
```

Every number comes from seeded data, queries and walks, so two runs print exactly the same tables.

## Reading order

First what is estimated, then the estimators, then the planner that uses them.

| File | What it holds |
|---|---|
| `src/schema.rs` | The six tables, their join edges and filter columns, and the seeded generator with its Zipf skew. |
| `src/query.rs` | A query (tables and filters) and its true cardinality, by weight propagation over the join tree. |
| `src/stats.rs` | The statistics the estimators share: exact marginals, the ndv of each edge, the join indexes. |
| `src/classic.rs` | Estimators 1 and 2: independence, and the aligned-bucket histogram join. |
| `src/wander.rs` | Estimator 3: wander join, random walks along the indexes. |
| `src/sketch.rs` | Estimator 4: Fast-AGMS join sketches. |
| `src/learned.rs` | Estimator 5: features of a query, ridge regression, and the trained `Model`. |
| `src/planner.rs` | Every connected left-deep join order, costed with C_out from an estimator's numbers. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/workload.rs` | Random connected queries with filters, including the correlated predicate pairs. |
| `src/checks/mod.rs` | The checks: the schema, wander join's bias, the q-error tables, the plan regret table. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. Each estimator uses only `schema`, `query` and `stats`, except `learned`, whose features
include the two classic estimates.

## Why the checks live in the library

The page tells readers to `cargo run` the lab and read its tables. So the binary has to run the checks, and the tests
have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print their
tables as they go, exactly as the single file did.

The plan-regret check needs the model the q-error check trains, so `check_qerror` returns it. Its test trains it
first.

## What is public

Only what the binary and the tests need: `checks`, with `Lab` (the database and its statistics) and `Model` (the
trained estimator). Their insides stay private. The lab is a harness that compares estimators, not a library to
estimate with, so there is no `tests/api.rs`: the unit tests at the bottom of each module show each estimator at work
on small cases.
