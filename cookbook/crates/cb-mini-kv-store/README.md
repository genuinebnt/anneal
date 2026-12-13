# cb-mini-kv-store

A small LSM-tree key-value store. Writes go to a write-ahead log, then to a sorted memtable. A full memtable becomes
an immutable SSTable file with a sparse index and a bloom filter. Compaction merges every table into one.

This was once a single 1,200-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
write path, what recovery does, the order of every delete and sync, and what is not promised.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mini-kv-store   # run every check, then print the demo and the model test's totals
cargo test --release -p cb-mini-kv-store  # the same checks, one test each, plus unit tests
```

Every check works in its own folder under the system's temporary directory, and removes it at the end.

## Reading order

Read the modules in the order a write travels: bytes, the log, a table, the merge, the store.

| File | Part |
|---|---|
| `src/error.rs` | `KvError` and `Result`. |
| `src/record.rs` | Keys and values, a CRC32, bounds-checked reads, and the record layout the log and the tables share. |
| `src/wal.rs` | The write-ahead log: frames, replay up to the first torn frame, appends that clean up after a failure. |
| `src/bloom.rs` | The bloom filter: double hashing, no false negatives, a few percent false positives. |
| `src/sstable.rs` | The table file: data, sparse index, bloom filter, checksummed footer; write, open and look up. |
| `src/merge.rs` | The k-way merge behind compaction: a min-heap over sorted runs, newest first. |
| `src/store.rs` | The store: open and recover, put, delete, get, scan, flush and compact. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/support.rs` | A seeded generator, a temporary folder, random keys and a bloom audit. |
| `src/checks/basics.rs` | A demo session, the merge on its own, and a damaged table that must be refused. |
| `src/checks/regressions.rs` | One check for each bug an earlier version had, most with an injected failure. |
| `src/checks/model.rs` | The model test: thousands of random operations, crashes and torn records against a `BTreeMap`. |
| `src/main.rs` | The binary: runs the checks in order and prints the report. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. `record` uses only `error`; `wal`
and `bloom` use `record`; `sstable` adds `bloom`; `merge` needs only the record types; `store` uses all of them.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

Most checks also reach inside the store. They make one delete fail during a compaction, cut a log append off
half-way, or watch every directory sync. That needs the store's fields and its `compact_with` and `append_with`
hooks, which are `pub(crate)`: only code inside the crate can call them.

## What is public

- `Store`, with `open`, `put`, `delete`, `get`, `scan`, `flush`, `compact` and `wal_len`.
- `KvError` and `Result`.
- `checks`, which the binary and the tests need. It includes `TempDir`, a folder that removes itself on drop.

The log, the tables, the bloom filter and the merge stay inside the crate.
