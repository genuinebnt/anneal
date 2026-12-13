# cb-tsm-time-series-engine

A small metrics database in the style of Prometheus's TSDB and InfluxDB's TSM engine. Samples belong to series, a
series is a set of labels, and an index of postings lists finds series by label. Writes go to a WAL and a head in
memory. A flush turns the head into an immutable block, compaction merges blocks, and retention drops old ones. A
crash keeps only the disk, and recovery rebuilds the rest.

This was once a single 1,600-line example file. It is now a crate with one module for each part of the engine, so you
can read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the design notes, what to read and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-tsm-time-series-engine    # every check, the cardinality table, galloping counts, workloads
cargo test --release -p cb-tsm-time-series-engine   # the same checks, one test each, plus unit tests
```

The galloping table counts probes, not time, so the output is the same on every machine.

## Reading order

Start with the bytes, then how series are found, then the engine itself.

| File | Stage |
|---|---|
| `src/codec.rs` | Zigzag varints, a bounds-checked read cursor, CRC-32, and the chunk format of a block. |
| `src/matchers.rs` | Label sets, a tiny anchored regex, and the four label matchers. |
| `src/postings.rs` | Sorted id lists: galloping intersect, union and difference. |
| `src/query.rs` | The aggregates, downsampling by step, the staleness marker and the lookback rule. |
| `src/disk.rs` | What survives a crash: WAL records, blocks, the disk, plus the failpoints, errors and counters. |
| `src/engine.rs` | The engine: the write path, series selection and the read path. |
| `src/compaction.rs` | Flush, compaction of overlapping blocks, retention and deletes with tombstones. |
| `src/recovery.rs` | Replay the WAL and finish an interrupted compaction. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The seeded generator and the random labels, matchers and write batches. |
| `src/checks/oracle.rs` | The brute-force oracle: one ordered map per label set. |
| `src/checks/workload.rs` | The random workloads, with four kinds of crash, compared with the oracle. |
| `src/checks/mod.rs` | The checks and what they measure. The binary and the tests both run them. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each one uses only the ones above it in the table. `compaction.rs` and `recovery.rs` add
methods to the `Engine` that `engine.rs` defines. Rust allows any number of `impl` blocks for one type, so each job
gets its own file.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each check
panics with a clear message when something is wrong, and returns what the binary prints.

## What is public

Every module of the engine is private, and its items are `pub(crate)`: visible to the other modules, not to the outside
world. The public API is small:

- `checks`, with one function per check, the structs they return and the constants they use.
- `Rng`, the seeded generator. The binary threads one generator through two checks, as the single file did.
