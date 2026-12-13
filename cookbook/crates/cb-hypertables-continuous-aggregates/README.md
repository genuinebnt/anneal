# cb-hypertables-continuous-aggregates

How a relational engine becomes a time-series store, in the style of TimescaleDB. A hypertable looks like one table
`(ts, device, value)`, but it is stored as many chunks keyed by time slot and device partition. A query with a time
or device predicate only visits the chunks that can match.

Old chunks are compressed into columnar segments, or dropped whole. A continuous aggregate keeps a rollup per bucket
and device, so a dashboard does not rescan the raw rows, and it stays right when late rows arrive.

This was once a single 1,080-line example file. It is now a crate with one module per layer, so you can read the
chunks, the segments, the continuous aggregate and gapfill one at a time. The behaviour and the checks are the same as
before. `src/lib.rs` keeps the original header: chunking, compression, retention, the invalidation log and what to
read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-hypertables-continuous-aggregates   # the demos, then 2000 random workloads
cargo test --release -p cb-hypertables-continuous-aggregates  # the same checks, one test each, plus unit tests
```

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/rows.rs` | A row, `time_bucket`, and the per-bucket aggregate (count, sum, min, max, last). |
| `src/segment.rs` | A compressed segment: one device, sorted by time, delta and XOR columns in varints, min/max metadata. |
| `src/hypertable.rs` | Chunks by time slot and device partition, chunk exclusion, compression, deletes and retention. |
| `src/cagg.rs` | The continuous aggregate: watermark, invalidation log, refresh, RealTime and Fresh reads. |
| `src/db.rs` | The facade that logs invalidations on every write and refreshes before retention. |
| `src/gapfill.rs` | NULL, zero, LOCF and linear fill over sparse buckets, with its oracle. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and the seed the binary starts from. |
| `src/checks/random.rs` | The seeded generator, and values whose sums are exact in any order. |
| `src/checks/oracle.rs` | The brute-force oracle: keeps every row, recomputes everything. |
| `src/checks/workload.rs` | Random operation sequences against the oracle, and the totals the binary prints. |
| `src/checks/demos.rs` | Gapfill, pruning and compression, and one continuous aggregate step by step. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. The binary runs the
first two checks in a row on one generator, as the old file did, so its output is the same. Each test starts from the
seed on its own.

## What is public

Every layer is `pub(crate)`: visible to the other layers and the checks, not to the outside world. The public API is
`checks`: one function per check, the generator `Rng` and the `SEED` the binary uses.

`AggRow::avg` is never called by the checks. It shows why the rollup stores `sum` and `count` instead of an average,
and carries an `allow(dead_code)` that says so.
