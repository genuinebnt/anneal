# cb-lsm-compaction-strategies

An LSM tree with four compaction policies: leveled, size-tiered, lazy leveling and FIFO. Every entry written and
read is counted, so the three amplifications (write, read, space) are exact, not estimated. Each run carries a bloom
filter, sized uniformly or the Monkey way.

This was once a single 1,070-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
each policy trades, when a tombstone may go, and how Monkey spends its bits.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-lsm-compaction-strategies   # run every check and print the tables
cargo test --release -p cb-lsm-compaction-strategies  # the same checks, one test each, plus unit tests
```

Every number in the tables comes from seeded workloads, so two runs print exactly the same output.

## Reading order

Read the modules in the order a write travels: the filter, one run, the tree, then the policies.

| File | What it holds |
|---|---|
| `src/bloom.rs` | The bloom filter each run carries, and `monkey_bits_per_key`: the same memory, fewer false positives in total. |
| `src/sst.rs` | One immutable sorted run: its entries, key range, sequence range and filter. |
| `src/tree.rs` | The tree: memtable, flush, the merge every policy uses, point lookups, range scans and the invariants. |
| `src/compaction.rs` | The four policies: what each one merges, and when. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/workload.rs` | The four seeded workloads, the `BTreeMap` model, and the harness that runs one policy on one workload. |
| `src/checks/mod.rs` | The checks: the bloom numbers, the table of every workload under every policy, and what the table must show. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

`tree.rs` and `compaction.rs` both add methods to `Tree`. The tree calls the policy after each flush, and the policies
call the tree's merge, so the two use each other. They are split by question: `tree.rs` answers "how do a write and a
read work", `compaction.rs` answers "what gets merged when".

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print
their tables as they go, exactly as the single file did.

Three checks read the finished runs of the big table (`run_matrix`). In the binary the table is built once. In the
tests each of those checks builds it again, which takes about a second.

## What is public

- `Tree`, `Policy` and `FilterMode`: write, read, scan, flush, compact and rebuild the filters.
- `Bloom` and `monkey_bits_per_key`.
- `M`, `T` and `KEYS`: the memtable size, the size ratio and the key space the workloads use.
- `checks`, with `Report`, `ReadCost` and `Matrix`, which the binary and the tests need.

The tree's counters (`Stats`) and its fields stay inside the crate. The checks read them; nothing outside needs to.
