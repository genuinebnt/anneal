# cb-vector-index-updates-persistence

A vector index that accepts writes while it serves queries, and survives a crash. Deletes come in three kinds:
tombstone, graph repair and rebuild. Writes land in a memtable and are sealed into immutable segments, LSM style.
Every write goes to a write-ahead log first, and a manifest is the atomic commit point. Compaction merges the
segments off the lock and swaps them in under a short write lock.

This was once a single 1,383-line example file. It is now a crate, with one module for each layer, so you can read
one layer at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
why deletes are hard in a graph, the four ideas, what is verified, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-vector-index-updates-persistence   # run the four parts and print their reports
cargo test --release -p cb-vector-index-updates-persistence  # the same checks, one test each, plus unit tests
```

Every part seeds its own generator, so two runs print exactly the same numbers.

## Reading order

Read the modules bottom up, the way a write travels down to the disk.

| File | What it holds |
|---|---|
| `src/util.rs` | A seeded xorshift generator, squared L2, a total order on `f32`, a sort that breaks ties by id. |
| `src/format.rs` | CRC-32, the typed `FormatError`, and the bounds-checked reader every parser uses. |
| `src/graph.rs` | The proximity graph: insert, best-first search, tombstones, graph repair, and the segment file format. |
| `src/segment.rs` | `Cfg`, and a segment: an immutable graph plus its live-docs bits. |
| `src/disk.rs` | The simulated disk, the WAL records and their replay, and the manifest. |
| `src/store.rs` | The store: put, delete, flush, two-phase compaction, search across segments, and crash recovery. |

The checks have their own folder. They are the four parts of the old file.

| File | What it holds |
|---|---|
| `src/checks/support.rs` | Recall, an exact top-k oracle, and clustered test data. |
| `src/checks/delete_strategies.rs` | Part A: the three delete strategies on one graph, at 30%, 60% and 80% deletes. |
| `src/checks/large.rs` | Part B: a large store, compaction, a restart, and a damaged segment file. |
| `src/checks/model.rs` | Part C: 1500 random operation sequences with crashes, against an oracle. |
| `src/checks/concurrency.rs` | Part D: four readers against a writer that inserts, deletes and compacts. |
| `src/checks/mod.rs` | The list of parts the binary and the tests call. |
| `src/main.rs` | The binary: runs the parts in order. |
| `tests/checks.rs` | One test for each part. |

Unit tests sit at the bottom of the module they test: the CRC check value, torn WAL tails, a tombstone that is
traversed but never returned, and recovery that deletes an orphan segment file.

The modules form a chain: each uses only modules before it in the reading order.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They reach
deep inside: they arm crash points, cut WAL records in half and flip bits in segment files. Only code inside the
crate can do that.

## What is public

Only `checks`, with its four part functions. The store is a teaching model with a simulated disk, not a library
to store vectors in, so its types stay `pub(crate)`. The unit tests show each layer at work on small cases.
