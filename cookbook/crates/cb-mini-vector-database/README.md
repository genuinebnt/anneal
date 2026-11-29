# cb-mini-vector-database

A small embedded vector database in one process. Collections have a schema. Writes go through a write-ahead log
into a memtable, and full memtables become immutable segments with an HNSW-lite graph and SQ8 codes. Searches can
filter on metadata, mix BM25 keyword scores with vector distance, and survive a crash at any point.

This was once a single 3,800-line example file. It is now a crate, with one module for each layer, so you can read one
layer at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
nine layers, what is verified, the limits, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mini-vector-database   # run every check, print the tables and a scripted session
cargo test --release -p cb-mini-vector-database  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules bottom up, in the order the header lists the layers.

| File | Layer |
|---|---|
| `src/error.rs` | `DbError` and `Result`. |
| `src/util.rs` | A seeded random number generator and a bitwise CRC-32. |
| `src/bitmap.rs` | A fixed-size set of row numbers: filter results and tombstones. |
| `src/schema.rs` | Layer 1: metrics as distances, field types, values, and validation before anything is logged. |
| `src/filter.rs` | The filter tree: how it matches a row, type checks and prints. |
| `src/filter_parser.rs` | The filter language's lexer and parser, with byte positions in errors and a depth limit. |
| `src/codec.rs` | The binary writer and the checked reader that the log and the snapshot share. |
| `src/wal.rs` | Layer 2: log frames, torn tails, and corruption in the middle. |
| `src/sq8.rs` | One-byte codes per dimension, scored during graph traversal. |
| `src/graph.rs` | HNSW-lite: build a layered graph, search it greedily. |
| `src/text.rs` | The tokenizer and BM25. |
| `src/config.rs` | The settings, and the atomic counters behind METRICS. |
| `src/segment.rs` | Layer 3: the immutable segment, its payload index and its postings. |
| `src/collection.rs` | Layer 4: memtable, segments, tombstones, and compaction in three steps. |
| `src/query.rs` | The query builder, the hit, and reciprocal rank fusion. |
| `src/search.rs` | Layers 6 and 7: the per-segment planner, rescoring, fallback, BM25 and hybrid search. |
| `src/snapshot.rs` | Layer 5: the snapshot format, byte for byte. |
| `src/db.rs` | The database: one lock, the simulated disk, crash points, checkpoint and recovery. |
| `src/protocol.rs` | Layer 9: the line protocol and its replies. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/support.rs` | Test schemas, random metadata and filters, and the logical content of a database. |
| `src/checks/blocks.rs` | Bitmaps, the filter printer and parser, and recovery from every cut of the log. |
| `src/checks/model.rs` | The model test against a brute-force oracle, over three metrics. |
| `src/checks/large.rs` | A larger collection: recall and plans per filter; snapshot round trips; hostile snapshots. |
| `src/checks/concurrency.rs` | Four readers against a writer that updates, deletes and compacts. |
| `src/checks/session.rs` | The scripted protocol session, and mangled lines that must not panic. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. One thing to know when you read
`search.rs`: it adds an `impl Collection` block, so the search methods live next to the planner rather than in
`collection.rs`. Rust allows any number of `impl` blocks for one type in a crate.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They reach
deep inside: they arm crash points, race a compaction job against writes, and compare the segments with an oracle.
Only code inside the crate can do that.

The checks print their report lines as they go, as the old file did. Under `cargo test` that output is captured and
shown only when a test fails.

The binary draws its random input from one generator, in a fixed order, so its output is the same on every run.
Each test starts its own generator from the same seed instead.

## What is public

The public API is the line protocol:

- `Db::new(Config::default())` opens an empty database in memory.
- `execute(&db, line)` runs one request line and returns the reply. Errors become `-ERR` replies; input never
  panics the server.
- `DbError` is the error the replies print.
- `Rng` and `checks` are what the binary and the tests need.

Everything else is `pub(crate)`: a layer is visible to the other layers, not to the outside world.
