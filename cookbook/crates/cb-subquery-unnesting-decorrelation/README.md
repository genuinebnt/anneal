# cb-subquery-unnesting-decorrelation

A correlated subquery reads, for every outer row, a value of that row. Run as written, it re-executes once per outer
row. This crate rewrites such queries into ordinary joins, the way HyPer, Umbra and DuckDB do (Neumann and Kemper,
"Unnesting Arbitrary Queries").

Every SQL shape is first written as a dependent join, run by re-execution. That naive plan defines the right answer.
The unnested plan must return exactly the same rows, NULLs and duplicates included.

This was once a single 1,150-line example file. It is now a crate with one module per stage, so you can read the
algebra, the executor and the rewrite one at a time. The behaviour and the checks are the same as before. `src/lib.rs`
keeps the original header: the push-down rules, the COUNT bug, the NOT IN pitfall and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-subquery-unnesting-decorrelation   # the plans, every check, the cost table
cargo test --release -p cb-subquery-unnesting-decorrelation  # the same checks, one test each, plus unit tests
```

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/expr.rs` | Values (`Option<i64>`), expressions with three-valued logic, and aggregates with their value over nothing. |
| `src/plan.rs` | The plan algebra with the dependent join, outer references, and an EXPLAIN printer. |
| `src/exec.rs` | The executor: counts every row, hashes joins on equality keys, re-runs a dependent join per outer row. |
| `src/decorrelate.rs` | The rewrite: the domain of distinct bindings, the push-down rules, and the COUNT-bug fix. |
| `src/shapes.rs` | SQL subquery shapes (scalar, EXISTS, IN, NOT IN, ANY, ALL, LATERAL) as naive dependent-join plans. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed the binary starts from. |
| `src/checks/random.rs` | The seeded generator, and random tables and subqueries. |
| `src/checks/demos.rs` | The COUNT bug, NOT IN with a NULL, and EXISTS and LATERAL, with their plans. |
| `src/checks/differential.rs` | 600 random queries (unnested == naive), and rows processed on a larger database. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The binary runs the
random checks in a row on one generator, as the old file did, so its output is the same. Each test starts from the
seed on its own.

## What is public

Every stage is `pub(crate)`: visible to the other stages and the checks, not to the outside world. The public API is
`checks`: one function per check, the generator `Rng` and the `SEED` the binary uses.

One expression is never built: `Expr::Not`. No shape needs it, because NOT IN is BOOL_AND over `<>` and NOT EXISTS is
an anti join. It stays so the expression language is complete, with an `allow(dead_code)` that says so.
