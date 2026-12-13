# cb-bw-tree-latch-free

A Bw-tree style B+tree where no thread ever takes a latch and no page is ever changed in place. A mapping table maps
each page id to the head of a chain of immutable records. A write prepends a delta and installs it with one
compare-and-swap. Consolidation folds a chain back into one base, splits happen in two steps that any thread can
finish, and an epoch scheme frees old chains only when no reader can still see them.

This was once a single 1,020-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
design, the liveness bug this tree once had and how it was fixed, and what the checks prove.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-bw-tree-latch-free   # run every check and print each tree's report
cargo test --release -p cb-bw-tree-latch-free  # the same checks, one test each, plus unit tests
```

The three single-threaded checks print the same report every run. The two concurrent checks race eight real threads,
so their page counts, CAS failures and allocations change from run to run. What they assert holds under any
schedule: the right contents, linearizable logs, bounded chains and pages, and no leak.

## Reading order

Read from the records up to the operations, then the hard part.

| File | What it holds |
|---|---|
| `src/lib.rs` | The limits: `MAX_PAGE`, `CONSOL` and `MAX_CHAIN`, and the compile-time check that ties them together. |
| `src/chain.rs` | The records (base, insert, delete, split), walking a chain, and the lookups a chain answers. |
| `src/epoch.rs` | Allocating and freeing records, the per-thread `Ctx`, epoch pins, and deferred freeing. |
| `src/tree.rs` | `BwTree`: the mapping table, `get`, `upsert`, `remove`, the leaf scan and the counters. |
| `src/smo.rs` | Structure modifications: descending with help-along, posting index entries, consolidation and splits. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, the thread and operation counts, and the seeded generator. |
| `src/checks/sequential.rs` | Against a `BTreeMap`, then the two worst schedules made deterministic with test hooks. |
| `src/checks/concurrent.rs` | Eight threads on disjoint keys, then on shared hot keys with a linearizability check. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

`tree.rs`, `epoch.rs`, `chain.rs` and `smo.rs` each add methods to `BwTree`. The operations in `tree.rs` call
`descend` and consolidation in `smo.rs`, and those call back into the records and the allocator. That is the shape of
the algorithm: the files are split by question, not by type.

## Unsafe code

The unsafe code is the same as in the single file, and still confined to records. `chain.rs` dereferences record
pointers (`Chain::next` and `rec`), `epoch.rs` frees them (`free_rec`) and marks a retired record `Send`. Each block
keeps its `SAFETY` comment, which says why the epoch pin protects it.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its reports. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print
their reports as they go, exactly as the single file did.

Two checks need test hooks: one makes every optional consolidation lose, the other stops every splitter after step 1.
`BwTree::with_test_hooks` sets them, and it is `pub(crate)`, so only the checks can build such a tree.

## What is public

- `BwTree` and `Ctx`: share one tree by reference between threads, give each thread its own context.
- `MAX_PAGE`, `CONSOL` and `MAX_CHAIN`.
- `checks`, `THREADS` and `OPS_PER_THREAD`, which the binary and the tests need.

Records, pins and the counters stay inside the crate.
