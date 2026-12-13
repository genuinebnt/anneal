# cb-slotted-pages-heap-file

How a row store keeps variable-length tuples in fixed-size pages. A slotted page holds a slot array at the front and
tuple bytes at the back. A heap file is the pages of a table plus a directory of how much room each page has.

The record id `(page, slot)` names a tuple forever, so an index can store it. Tuples move inside a page when it
compacts, move to another page when they grow, and spill to overflow pages when they are big. The rid stays the same
through all of it.

This was once a single 1,130-line example file. It is now a crate with one module per layer, so you can read the page,
the stores, the records and the heap file one at a time. The behaviour and the checks are the same as before.
`src/lib.rs` keeps the original header: the page layout, the update rules, the placement strategies and what to read
next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-slotted-pages-heap-file   # every check, then the placement and workload tables
cargo test --release -p cb-slotted-pages-heap-file  # the same checks, one test each, plus unit tests
```

The file-backed store uses `std::os::unix::fs::FileExt`, so the crate builds on Unix, as the old file did.

## Reading order

Each module uses only the modules above it.

| File | Stage |
|---|---|
| `src/page.rs` | One slotted page: slots, tombstones, exact free-space accounting, compaction and the checksum. |
| `src/store.rs` | The `PageStore` trait, a counted memory disk and a real file with positional IO. |
| `src/record.rs` | Record ids, and the inline, forward, overflow and moved records a slot can hold. |
| `src/heap.rs` | The heap file: page directory and placement, inserts, updates with forward pointers, overflow chains, scans. |
| `src/invariants.rs` | What must hold after every operation, and the space accounting the tables print. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks. |
| `src/checks/random.rs` | The seeded generator, random record sizes and the digest. |
| `src/checks/demos.rs` | One page through a compaction, updates and overflow, and checksums. |
| `src/checks/model.rs` | The model test against a `HashMap`, and the two stores that must agree. |
| `src/checks/workloads.rs` | Placement strategies and space utilisation by workload. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

One thing changed shape. The old file counted compactions in a global atomic. Tests run on several threads at once,
and one check asserts that an insert compacted exactly once, so a global count would make it flaky. The counter is now
per thread (`thread_local!`). The binary runs on one thread, so it prints the same numbers as before.

## What is public

Every layer is `pub(crate)`: visible to the other layers and the checks, not to the outside world. The public API is
`checks`, with one function per check.
