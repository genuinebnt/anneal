# cb-mvcc-version-storage-gc

An MVCC engine built from swappable parts, following Wu et al.'s split of the design into independent decisions:

- **concurrency control**: MVTO or MVOCC-lite,
- **commit-timestamp lookup** through a transaction table, so a commit never rewrites its versions,
- **version storage**: append-only oldest-first or newest-first, time-travel, or delta (undo records),
- **garbage collection**: off, cooperative, background vacuum, or epoch-based,
- **index pointers**: physical against logical, counted.

The same random histories run through every combination, and every read is compared with a trivial oracle.

This was once a single 1,200-line example file. It is now a crate with one module per decision, so you can read one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: each
decision, the real systems that made it, and what was checked.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mvcc-version-storage-gc   # run every check, then print the tables
cargo test --release -p cb-mvcc-version-storage-gc  # the same checks, one test each, plus unit tests
```

The output is the same on every run. All histories come from seeded generators, and the tables count steps and
bytes, not time.

## Reading order

Start with visibility, then where versions live, then the engine on top.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, and the `Ts` and `Row` types. |
| `src/visibility.rs` | Stamps, the transaction table, and the rule that decides whether a reader sees a version. |
| `src/storage/mod.rs` | The `Storage` trait every scheme implements, the shared chain scan, and `make_store`. |
| `src/storage/chain.rs` | Append-only storage, oldest-first (O2N) or newest-first (N2O). |
| `src/storage/time_travel.rs` | Time-travel storage: the newest version in place, older ones in a version table. |
| `src/storage/delta.rs` | Delta storage: the newest row in place, older versions as undo records. |
| `src/engine/mod.rs` | The engine: MVTO and MVOCC-lite transactions, the oracle, and the secondary index. |
| `src/engine/gc.rs` | The watermark, the three collectors, and the final check after every history. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call, and the seeded generator. |
| `src/checks/histories.rs` | The history generator, the scripted demo, and 1000 random histories in 32 combinations. |
| `src/checks/perf.rs` | The update-heavy table per storage and GC mode, and the index-maintenance counts. |
| `src/main.rs` | The binary: runs the checks in order and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Each module uses only the ones above it in the table. `storage/mod.rs` names its three schemes only in `make_store`.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

The checks read the engine's counters, its outcome trace and its store. Those fields are `pub(crate)`, so only code
inside the crate can see them.

`gc.rs` is a child of `engine`, so its `impl Eng` block can use the engine's private fields. The three storage
schemes are children of `storage` in the same way, and their types are `pub(super)`: only `make_store` builds them.

## What is public

Only what the binary, the tests and the public signatures need. The rest is `pub(crate)`: the checks reach it from
inside the crate.

- `Eng`, with `new`, `begin`, `read`, `write`, `commit`, `step` and `finish`, and the choices it is built from: `Cc`,
  `Gc`, `Scheme` and `Kind`. The watermark, direct aborts and single GC passes are crate-only.
- The `Storage` trait and `make_store`, with `Lookup`, which its `lookup` returns (only `row` is public).
- `Stamp`, `TxState`, `Entry`, `TxTable`, `Vis` and `visible`: the visibility rule on its own.
- `Ts`, `COLS`, `Row`, and `checks`, which the binary and the tests need.
