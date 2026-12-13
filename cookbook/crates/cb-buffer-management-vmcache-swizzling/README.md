# cb-buffer-management-vmcache-swizzling

Two modern answers to one question: how can a storage engine be as fast as an in-memory structure when the data is
bigger than RAM?

The classic buffer pool looks every page up in a hash table and pins it, on every access. With everything cached,
that lookup is pure overhead.

- **Part A, pointer swizzling** (LeanStore, Umbra). A child reference in a B+tree node holds either a page id or a
  direct reference to the cached frame. A hot traversal follows those references and never touches a hash table. A
  cooling FIFO picks pages to evict without bookkeeping on every hit.
- **Part B, vmcache.** Page ids work as addresses, and one state word per page holds a latch and a version. Readers
  write nothing: they read optimistically and check the version afterwards.

This was once a single 1,270-line example file. It is now a crate with a folder for each part, so you can read one
design at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: both
designs, their rules, and what is simulated.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-buffer-management-vmcache-swizzling   # run every check, then print the tables
cargo test --release -p cb-buffer-management-vmcache-swizzling  # the same checks, one test each, plus unit tests
```

Some numbers change from run to run. The two `ns/op` lines are wall-clock timings, printed and never asserted. In the
stress runs, eight real threads race, so the fault, eviction, write-back and retry counts depend on the scheduler.
The number of updates is fixed by the seeds, and the checks only assert what holds under any interleaving: every
update is intact, no page goes back in time, and nothing latched is evicted.

## Reading order

Start with Part A, from the pages up.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the seeded generator. |
| `src/swizzling/mod.rs` | What pointer swizzling is, and what Part A exports. |
| `src/swizzling/node.rs` | Swips, B+tree nodes, the disk (which refuses a swizzled swip) and the bulk loader. |
| `src/swizzling/tree.rs` | The `Pool` trait, and `get`, `update` and `scan`, written once for both pools. |
| `src/swizzling/swizzle_pool.rs` | Swizzling with a cooling FIFO, and the check of the one-parent invariants. |
| `src/swizzling/hash_pool.rs` | The baseline: a hash-table lookup and a CLOCK bit on every access. |

Then Part B.

| File | What it holds |
|---|---|
| `src/vmcache/mod.rs` | What vmcache is, and what Part B exports. |
| `src/vmcache/page.rs` | The page-state word (state and version) and the checksummed test pages. |
| `src/vmcache/cache.rs` | Exclusive and shared latches, faults, the clock, and optimistic reads. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/workload.rs` | The skewed workload both pools run against a `BTreeMap`, and the disk-image check. |
| `src/checks/swizzling.rs` | Tiny pools with invariants after every operation, and the comparison table. |
| `src/checks/vmcache.rs` | Deterministic interleavings, and the stress test with 8 threads. |
| `src/main.rs` | The binary: runs the checks in order and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Inside each folder, a module uses only the ones above it in the table (unit tests aside). The two parts never use each
other.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its tables. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

The vmcache checks read the state words and the disk directly, and the comparison reads the disk's write counter.
Those fields are `pub(crate)`, so only code inside the crate can see them.

## What is public

Only what the binary, the tests and the public signatures need. The rest is `pub(crate)`: the checks reach it from
inside the crate.

- Part A: `build_tree`, the `Pool` trait with `PoolStats` (its `node_accesses` and `hash_lookups` are public), the
  two pools `SwizzlePool` and `HashPool`, and `get`, `update` and `scan`. `Node`, `Swip` and `Disk` are public
  because the `Pool` trait hands them out; their internals are not.
- Part B: `VmCache` with `new`, `increment`, `optimistic_read`, `try_optimistic`, `lock_shared`, `unlock_shared` and
  `resident_pages`, plus `PageData` and `verify_page`. The exclusive latch, the state-word helpers and the flush
  are crate-only.
- `checks`, which the binary and the tests need.
