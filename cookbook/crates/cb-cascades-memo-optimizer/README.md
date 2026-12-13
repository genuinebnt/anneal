# cb-cascades-memo-optimizer

The heart of a Cascades query optimiser, for select-filter-join queries with an optional ORDER BY. A memo holds groups
of equivalent expressions. Transformation rules add new expressions, and implementation rules turn them into costed
physical plans. A Sort enforcer competes when no plan delivers the required order, and branch-and-bound cuts a
candidate as soon as it costs more than the best plan so far.

This was once a single 1,500-line example file. It is now a crate with one module for each part of the optimiser, so
you can read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the design, the comparison with Volcano, Orca and Calcite, and what to read.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cascades-memo-optimizer    # EXPLAIN, the memo of a 3-clique, every check and its counts
cargo test --release -p cb-cascades-memo-optimizer   # the same checks, one test each, plus unit tests
```

Two lines print a wall-clock time in brackets. Those depend on your machine and are never asserted. Every other
number is a count or a cost, the same on every machine.

## Reading order

Read the input first, then the memo, then the search that fills it.

| File | Stage |
|---|---|
| `src/query.rs` | The query: tables, statistics, join edges, filters, ORDER BY and the cardinality estimate. |
| `src/cost.rs` | The cost model. The memo search and the brute force share it. |
| `src/memo.rs` | Groups, logical and physical expressions, duplicate detection, winners. |
| `src/search.rs` | The Cascades tasks on an explicit stack, the enforcer, and branch-and-bound in OptimizeInputs. |
| `src/rules.rs` | Transformation rules with their promise, and the implementation rules. |
| `src/plan.rs` | The chosen plan: which order it delivers, and EXPLAIN. |
| `src/brute.rs` | The first oracle: every bushy join tree, costed with the same model. |
| `src/exec.rs` | The second oracle: run the plan on rows and compare with the unoptimised query. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The seeded generator, random tables of rows and random connected queries. |
| `src/checks/mod.rs` | The checks and what they count. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

Most modules form a chain, each using only the ones above it. One cycle stays, because it is the optimiser's shape:
`search.rs`, `rules.rs` and `plan.rs` each hold an `impl Optimizer` block. The task loop in `search.rs` calls the
rules, the rules push new tasks, and `run` ends by extracting the plan. Rust allows any number of `impl` blocks for one
type, so each job gets its own file.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each check
panics with a clear message when something is wrong, and returns what the binary prints.

## What is public

Every module of the optimiser is private, and its items are `pub(crate)`: visible to the other modules, not to the
outside world. The public API is only `checks`: one function per check, the structs they return, and the constant
for the number of random queries.
