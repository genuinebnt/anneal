# cb-parallel-query-morsel-exchange

A miniature parallel query executor. It runs two TPC-H flavoured queries over generated tables on 1, 2, 4 and 8
workers. The work is cut into small morsels that workers claim from one atomic counter, so a fast worker simply takes
more of them.

All arithmetic is on integers, so the parallel answer must equal a row-at-a-time oracle exactly, not just closely.

This was once a single 1,150-line example file. It is now a crate with one module per idea, so you can read the
scheduler, the hash-table builds and the exchanges one at a time. The behaviour and the checks are the same as before.
`src/lib.rs` keeps the original header: morsels, pipeline breakers, exchanges, Amdahl's law and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-parallel-query-morsel-exchange   # every check, then the scaling, skew and sort tables
cargo test --release -p cb-parallel-query-morsel-exchange  # the same checks, one test each, plus unit tests
```

The timings depend on your machine and its core count. They are printed, never asserted. The steal counts in the skew
table change from run to run too: stealing depends on which thread gets there first.

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/tables.rs` | The column-stored tables (lineitem, orders, customer) and the seeded generator that fills them. |
| `src/morsels.rs` | The scheduler: one atomic counter, stealing lanes, and `run_pipeline` with thread-local state. |
| `src/hash_build.rs` | The pipeline breaker: a shared hash table built serially, striped, or partitioned. |
| `src/queries.rs` | Q1 (scan, filter, aggregate) and Q3 (a three-way join and top 10), each with its oracle. |
| `src/exchange.rs` | Hash-partition, broadcast and gather-merge exchanges between threads, and sample sort. |
| `src/skew.rs` | Static slices against dynamic morsels and stealing, on a workload with hot rows. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks. |
| `src/checks/correctness.rs` | The worked example, 200 random queries against the oracle, the exchanges and the stealing dispatcher. |
| `src/checks/measure.rs` | Speed-up against the Amdahl prediction, the skew table, parallel sorts and exchange traffic. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The measurements
are checks too: each one asserts that every answer is right before it prints a time.

## What is public

Every stage is `pub(crate)`: visible to the other stages and the checks, not to the outside world. The public API is
`checks`, with one function per check.
