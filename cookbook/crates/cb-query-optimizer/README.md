# cb-query-optimizer

A cost-based query optimizer in miniature. It collects statistics, estimates how many rows a condition keeps,
rewrites the plan with rules, costs physical operators, orders the joins with Selinger's dynamic programming, and
runs the result on Volcano iterators. Every stage is checked: the DP against brute force, the optimised plans
against naive ones.

This was once a single 2,500-line example file. It is now a crate, with one module for each stage, so you can read
one stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the pipeline, the cost model, why estimates break and what is not implemented.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-query-optimizer   # the tour (sections 1 to 6), then every check (section 7)
cargo test --release -p cb-query-optimizer  # the same sections and checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/util.rs` | NULL, a row, a seeded RNG and a Zipf sampler. |
| `src/catalog.rs` | 1. The catalog and the statistics ANALYZE collects: NDV, histograms, most common values. |
| `src/expr.rs` | Expressions, and how they evaluate (NULL makes every comparison false). |
| `src/estimate.rs` | 2. Cardinality estimation: selectivity of each kind of condition, and the q-error. |
| `src/data.rs` | Tables built from rows, the shop the demo uses, random databases for the checks. |
| `src/logical.rs` | 3a. The logical plan, and the naive plan of a query. |
| `src/rules.rs` | 3b. Rewrite rules run to a fixpoint: folding, splitting, pushdown, pruning. |
| `src/physical.rs` | 4. Physical operators, the cost model and interesting orders. |
| `src/join_graph.rs` | 5a. The join graph and the search context. |
| `src/join_order.rs` | 5b. DP (bushy and left-deep), greedy GOO, and `optimize`, the whole pipeline. |
| `src/explain.rs` | 6. EXPLAIN. |
| `src/exec.rs` | 7. Execution: Volcano iterators. |

The demo and the checks have their own files.

| File | What it holds |
|---|---|
| `src/demo.rs` | Sections 1 to 6 of the tour, each returning its text. |
| `src/checks/brute_force.rs` | The oracle: every join tree, costed. |
| `src/checks/generate.rs` | Random queries, and small plan inspectors. |
| `src/checks/differential.rs` | Section 7 (a) to (d): DP against brute force, optimised against naive, greedy against DP. |
| `src/checks/regressions.rs` | Section 7 (h): bugs that once got through. |
| `tests/checks.rs` | One test for each section and each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the demo and the checks live in the library

The page tells readers to `cargo run` the project and read the tour: the statistics, the q-errors, the plan before
and after the rules, the EXPLAIN. Each section also asserts what it shows. So the binary has to run them, and the
tests have to run the same ones. Both can only reach the library, so `src/demo.rs` and `src/checks/` live there.
Each section builds a `String` instead of printing, so a test can run it without the noise, and `main` prints it.

## What is public

The public API is what a user of the optimizer needs:

- `make_db` and `spec` build tables; `Db::catalog` gives the statistics to plan with.
- `Query`, `Expr`, `BinOp`, `ColRef` and the helpers `col`, `bin`, `and2`, `or2` write a query.
- `optimize` plans it, `explained` prints the plan, `run` executes it.
- `demo` and `checks`, for the binary and the tests.

Everything else is `pub(crate)` or private: the logical plan, the rules, the cost constants, the DP and the iterators
never leave the crate.
