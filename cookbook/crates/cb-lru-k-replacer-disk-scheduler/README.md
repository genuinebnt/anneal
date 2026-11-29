# cb-lru-k-replacer-disk-scheduler

A database buffer pool in three pieces. An LRU-K replacer decides which frame to evict, and a one-off scan cannot
push out the pages that are reused. A disk scheduler thread owns the disk, batches the requests it is sent, orders them
and coalesces writes. The buffer pool joins the two: latched frames, pin counts, and RAII page guards.

This was once a single 1,000-line example file. It is now a crate, with one module for each piece, so you can read
one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how each
piece works, and what the checks prove.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-lru-k-replacer-disk-scheduler   # run every check and print what each one saw
cargo test --release -p cb-lru-k-replacer-disk-scheduler  # the same checks, one test each, plus unit tests
```

Two lines change from run to run, because they depend on how real threads are scheduled. The scheduler line counts
how many requests the worker saw per batch, and the concurrency line counts hits, misses and write-backs and prints
the time. The checks assert only what holds under any schedule: the right data on disk, no torn page, no lost write.

## Reading order

The three pieces in the order the header lists them.

| File | What it holds |
|---|---|
| `src/lib.rs` | The page size, and the test page layout: word 0 is the page id, every other word one version number. |
| `src/replacer.rs` | `LruKReplacer`: backward K-distance, +infinity for frames with fewer than K accesses. |
| `src/scheduler.rs` | `Disk` and `DiskScheduler`: the worker thread, its batches, and a shutdown that drains the queue. |
| `src/pool.rs` | `BufferPool`, `ReadGuard` and `WriteGuard`: pins, latches, dirty bits and write-back. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, and the seeded generator. |
| `src/checks/replacer.rs` | A brute-force oracle with the full history, and the replacer against it for K = 1, 2 and 3. |
| `src/checks/pool.rs` | The scheduler's guarantees, the pool's semantics, and eight threads on one 12-frame pool. |
| `src/checks/hit_ratio.rs` | LRU, CLOCK, LRU-2 and LRU-3 on a scan-polluted trace, and the real pool against that simulation. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: `replacer` and `scheduler` use nothing but `lib.rs`, and `pool` is built on both.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it saw. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print
their lines as they go, exactly as the single file did.

The concurrency check has a watchdog. If no buffer-pool operation finishes for 30 seconds, it reports a deadlock and
exits the process with code 1, so a hang fails the run instead of stalling it.

## What is public

- `LruKReplacer`, `Disk`, `DiskScheduler`, `BufferPool`, `ReadGuard` and `WriteGuard`, with the methods the header
  describes.
- `Page`, `PAGE_SIZE`, `WORDS`, and the test-page helpers `make_page`, `check_page`, `word` and `set_word`.
- `checks`, which the binary and the tests need.

The pool's metadata (`State`), the scheduler's requests and its counters stay inside the crate.
