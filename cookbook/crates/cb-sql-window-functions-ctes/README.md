# cb-sql-window-functions-ctes

The parts of modern SQL that plain `SELECT ... GROUP BY` cannot do, run over in-memory tables of nullable integers:

- **window functions** (ROW_NUMBER, RANK, NTILE, LAG, LEAD, FIRST/LAST_VALUE and aggregates over ROWS and RANGE
  frames),
- **CTEs**, materialised or inlined, and **recursive CTEs** by semi-naive fixpoint,
- **LATERAL** joins and correlated subqueries, and their decorrelation,
- **GROUPING SETS, ROLLUP and CUBE** with the GROUPING() bits.

Each fast implementation is checked against a naive one that follows the definition, on hundreds of random tables.

This was once a single 1,250-line example file. It is now a crate with one module per construct, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the window
algorithm step by step, naive against semi-naive recursion, and how grouping sets are derived.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-sql-window-functions-ctes   # run every check, then print the demos and counts
cargo test --release -p cb-sql-window-functions-ctes  # the same checks, one test each, plus unit tests
```

One line changes from run to run: the three timings of the sliding MIN (segment tree, naive rescan, prefix-sum
SUM). They are printed, never asserted. Its checksum and everything else is fixed by the seeds.

## Reading order

Start with window functions, then the other constructs.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the `Row` type (`None` is NULL). |
| `src/window/mod.rs` | What window functions are, and what the module exports. |
| `src/window/spec.rs` | ORDER BY keys, frame bounds, window specs and the 14 functions; the sort key and RANGE targets. |
| `src/window/segtree.rs` | A segment tree for MIN and MAX over any range, because they cannot be "un-added". |
| `src/window/fast.rs` | The window operator: sort, partition, frame, evaluate with prefix sums and the segment tree. |
| `src/window/naive.rs` | The reference: every frame re-derived from the definition. |
| `src/cte.rs` | A small query tree, `WITH` (materialised or inlined) and `WITH RECURSIVE` (naive or semi-naive). |
| `src/grouping.rs` | ROLLUP and CUBE as grouping sets, the one-pass derivation and the per-set reference. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call, and the seeded generator. |
| `src/checks/tables.rs` | Random tables with NULLs and ties, random window specs, and the function list. |
| `src/checks/window.rs` | The demo (with the LAST_VALUE gotcha), 500 random tables, and the sliding-MIN timing. |
| `src/checks/cte.rs` | Materialised against inlined CTEs, and recursive CTEs against three oracles. |
| `src/checks/lateral.rs` | LATERAL top-2 per group and a correlated MAX, each against its reformulation. |
| `src/checks/grouping.rs` | The ROLLUP demo, and one pass against per-set rescans on 200 tables. |
| `src/main.rs` | The binary: runs the checks in order and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

LATERAL has no module of its own. A LATERAL join is a nested loop with the outer row as a parameter, so the check
writes it out right next to the formulation it must equal.

Inside `window/`, a module uses only the ones above it in the table. `cte` and `grouping` use no other module.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its output. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

## What is public

Only what the binary, the tests and a first-time reader need. The rest is `pub(crate)`: the checks reach it from
inside the crate.

- The window spec as plain data, with public fields: `OrderKey`, `Bound`, `Mode`, `Frame`, `WindowSpec` and `WFn`.
  Then `window_fast` and `window_naive` evaluate a function over a spec.
- `Query`, `Env` (its `tables` are public) and `with_ctes`. Recursive CTEs and the scan counter are crate-only.
- `rollup` and `grouping_fast`. `cube` and the per-set reference are crate-only.
- `Row`, and `checks`, which the binary and the tests need.
