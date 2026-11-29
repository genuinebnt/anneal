# cb-kway-merge-family

One idea in many costumes: repeatedly take the smallest head among k sorted sources. A binary heap does it, a loser
tree does it with fewer comparisons, and a lazy iterator does it for any `Ord` type. Then the same merge sorts
data bigger than memory, compacts an LSM tree, and answers a handful of interview classics.

This was once a single 1,100-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
each part shows, why the tie-break matters, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-kway-merge-family   # run every check and print one line per part
cargo test --release -p cb-kway-merge-family  # the same checks, plus unit tests and the public API
```

Every input comes from one seeded generator, so two runs print exactly the same counts.

## Reading order

Read the modules in the order of the parts. Each part builds on the one before.

| File | What it holds |
|---|---|
| `src/heap_and_loser_tree.rs` | Part 1: a binary-heap merge and a loser tree, both counting key comparisons. |
| `src/kmerge.rs` | Part 2: `KMerge`, the lazy merge iterator, stable on ties by source index. |
| `src/applications.rs` | Part 3: external-sort passes with block IO counts, LSM compaction, k sorted linked lists. |
| `src/classics.rs` | Part 4: smallest range, k-th in a sorted matrix, k smallest pair sums, ugly numbers, top-k, median of k arrays. |
| `src/two_way.rs` | Part 5: galloping, a branchless merge, and merge path for p threads. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The seeded generator, the random lists, the sort oracle, and `run_through`, which runs the parts in order. |
| `src/checks/merges.rs` | Parts 1 and 2: the heap against the loser tree, then the adapter's stability and laziness. |
| `src/checks/applications.rs` | Part 3, each application against its oracle. |
| `src/checks/classics.rs` | Part 4, each classic against brute force. |
| `src/checks/two_way.rs` | Part 5, each variant against the linear merge, and merge path's balance. |
| `src/main.rs` | The binary: runs every part. |
| `tests/checks.rs` | One test for each part, and one that pins the counts the binary prints. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. Only `applications.rs` uses an earlier part: LSM compaction runs on the `KMerge` adapter.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it prints. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`.

One generator runs through all five parts, as it did in the single file. That is why the printed counts are the same
as before. It also means a part's inputs depend on the parts before it, so each test runs the parts up to its own
(`run_through(3)` runs parts 1, 2 and 3). The whole run takes well under a second.

## What is public

- `heap_merge` and `loser_tree_merge`: merge sorted `u32` lists and count the comparisons.
- `kmerge` and `KMerge`: merge any sorted iterators of an `Ord` type, lazily and stably.
- `external_sort`, `lsm_compact` and `Kv`: two of the applications.
- `smallest_range` and `nth_ugly`: two of the classics.
- `gallop_merge` and `merge_path_parallel`: two of the two-way variants.
- `checks`, with `run`, `run_through` and `Counts`, which the binary and the tests need.

Everything else (the loser tree itself, the run readers, the linked list, the oracles) stays inside the crate. The
checks use it; nothing outside needs to.
