# cb-logging-schemes-group-commit

Three questions every durable store answers, in three parts.

1. **What goes into a log record?** The same workload is logged three ways: physical (page images), physiological
   (ARIES: a page, a slot and a small operation) and logical (the commands, VoltDB-style). Each is crash-tested
   at random points, with and without checkpoints.
2. **How do commits share an fsync?** Group commit with real threads: a leader fsyncs for everyone who is waiting.
   Then asynchronous commit, which acknowledges before the flush and so can lose acknowledged commits.
3. **How do many threads append to one log?** A log buffer ring: one atomic `fetch_add` claims space, and the
   record is published by writing its header last.

This was once a single 1,400-line example file. It is now a crate with one module for each stage, so you can read
one part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the three schemes, recovery, the checkpoint kinds, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-logging-schemes-group-commit   # every check, each printing its part of the report
cargo test --release -p cb-logging-schemes-group-commit  # the same checks, one test each, plus unit tests
```

The fsync is simulated: a 1 ms sleep inside a device that does one fsync at a time. Throughput, latency and
recovery time depend on your machine and the scheduler. They are printed, never asserted. Batching is proved with
fsync counts instead.

## Reading order

Read the parts in the header's order. Each file uses only the files above it.

| File | Stage |
|---|---|
| `src/records.rs` | Part 1: the page store, the commands, slot operations, the log records of all three schemes, checkpoint policies. |
| `src/db.rs` | The logging store: transactions, steals under the WAL rule, aborts with compensation records, checkpoints, crash events. |
| `src/recovery.rs` | Recovery: analysis, redo and undo, or re-execution for the logical log. |
| `src/group_commit.rs` | Part 2: the simulated fsync device and the leader / follower commit protocol. |
| `src/ring.rs` | Part 3: the log buffer ring with atomic LSN allocation. |

The checks have their own files.

| File | What it holds |
|---|---|
| `src/checks/part1_schemes.rs` | Logical-logging hazards, the fuzzy checkpoint's redo start, log volume, and the crash test. |
| `src/checks/part2_group_commit.rs` | The group commit table, batching proved deterministically, injected device crashes, asynchronous commit. |
| `src/checks/part3_ring.rs` | Eight writers through a small ring; the flushed stream is checked record by record. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read the tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check prints
its part of the report as it goes, and panics with a clear message when something is
wrong. Under `cargo test` the printing is captured.

## What is public

Only `checks`, with one function per section of the report. Every stage is `pub(crate)`: visible to the other
stages, not to the outside world.
