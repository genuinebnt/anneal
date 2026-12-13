# cb-dbperf-latches-timestamps

Concurrency costs, measured. Crate 12 of the [database performance chapter](../../../docs/cookbook/DB_PERF_PLAN.md).

| Module | What |
|---|---|
| `index` | one fixed-shape index (4,096 leaves, 32 keys each, no splits) behind three schemes: one global mutex, a `RwLock` per leaf, and an optimistic version lock per leaf (readers write nothing and retry if the version moved; every field is an atomic, so a torn read is a retry, not undefined behaviour) |
| `timestamps` | four allocators: one shared counter, leased blocks of 64, four sharded counters, and a per-thread clock with the thread id in the low bits |
| `versions` | which version a snapshot sees: a linked chain walked newest first, against a sorted array with binary search |
| `locktable` | a record lock table (shared and exclusive, try-only so it cannot deadlock) split into 1 to 256 mutex-guarded shards |
| `litmus` | the optimistic read protocol alone, with the writer's or the reader's fence removed, counting torn records that a reader accepted |

Checks (`tests/oracle.rs`, 9, the ninth: the fenced protocol never accepts a torn record): each index equals a `BTreeMap` for 40,000 random operations; readers never see a torn or foreign value while two writers overwrite; four writers on one leaf lose no update;
inserts that shift a leaf never pair a key with another key's value (**mutation checked**: removing the optimistic reader's version check makes this test fail, with "paired with a value of another key" or a key that
"vanished"); every allocator gives unique stamps and increasing stamps per thread; leased blocks are shown to violate real-time order while the global counter does not; both version chains return the newest visible
version for every snapshot; the lock table gives mutual exclusion and reader sharing at 1, 4 and 64 shards and leaves no entry behind.

## Run it

```sh
cargo run --release -p cb-dbperf-latches-timestamps             # about 3 minutes
cargo run --release -p cb-dbperf-latches-timestamps -- litmus 30  # only the litmus check, 30 s per row
cargo test --release -p cb-dbperf-latches-timestamps            # 9 checks
```

## What one run showed

The x86 tables first; the Apple M4 Pro run follows them.

4 vCPU x86-64 VM: **rows with 8 threads share 4 cores, so they show oversubscription as well as contention**. Timings moved 10 to 40 percent between runs.

| Mops/s, 65,536 keys | threads | mutex | leaf RwLock | optimistic | retries per op |
|---|---|---|---|---|---|
| uniform, read only | 1 / 4 / 8 | 37 / 4.1 / 3.9 | 30 / 52 / 44 | 25 / 108 / 100 | 0 |
| uniform, 95% read | 1 / 4 / 8 | 22 / 3.3 / 3.2 | 32 / 39 / 36 | 29 / 79 / 57 | 0 / 0.0001 / 0.047 |
| uniform, 50% read | 1 / 4 / 8 | 20 / 3.2 / 3.0 | 32 / 40 / 37 | 19 / 58 / 33 | 0 / 0.003 / 0.23 |
| hot (80% on 1%), 95% read | 1 / 4 / 8 | 45 / 3.4 / 3.6 | 41 / 28 / 28 | 30 / 76 / 51 | 0 / 0.005 / 0.07 |
| hot, 50% read | 1 / 4 / 8 | 35 / 3.1 / 3.1 | 32 / 24 / 23 | 29 / 40 / 25 | 0 / 0.02 / 0.38 |

| Timestamps, Mops/s | 1 thread | 2 | 4 | 8 |
|---|---|---|---|---|
| one shared counter | 155 | 27.5 | 23 | 26 |
| leased blocks of 64 | 2,353 | 693 | 719 | 738 |
| four sharded counters | 123 | 243 | 469 | 363 |
| per-thread clock + id | 36 | 72 | 144 | 147 |

| ns per lookup, 4 M versions in all | 1 | 16 | 64 | 256 | 1,024 |
|---|---|---|---|---|---|
| list, newest snapshot | 48 | 24 | 12 | 3 | 3 |
| list, snapshot older than every version but one | 37 | 550 | 6,562 | 29,255 | 140,048 |
| sorted array, newest | 70 | 106 | 88 | 102 | 145 |
| sorted array, oldest | 60 | 82 | 75 | 93 | 142 |

| Lock table, Mops/s | shards | 1 | 4 | 16 | 64 | 256 |
|---|---|---|---|---|---|---|
| 1 M keys, 1 thread | | 23.8 | 23.9 | 23.4 | 24.0 | 23.9 |
| 1 M keys, 4 threads | | 2.9 | 4.2 | 9.5 | 15.4 | 20.5 |
| 64 hot keys, 8 threads | | 3.9 | 5.2 | 11.2 | 15.7 | 16.4 |

- One mutex was the fastest scheme on one thread (37 against 30 and 25 Mops/s read only) and fell 9 times at 4 threads (4.1). The per-leaf read lock held its level (52) and the optimistic version lock
  doubled it (108). On read-only work the optimistic reader beat the read lock by 2 times at 4 threads because it writes nothing: a read lock still increments a shared counter.
- **Honest negative:** on one thread the optimistic scheme was the slowest (25 against 37). Part of that is this implementation: its leaf is a linear scan of 16 atomics where the other two binary search a plain array. The comparison is not clean on that point.
- Writes eroded the advantage. At 50% writes and 8 threads the optimistic scheme (33) was no better than the read lock (37): each op retried 0.23 times on a uniform load and 0.38 on a hot one. On hot, write-heavy loads the read lock lost less than its reputation says (23, against 25 optimistic).
- One shared timestamp counter went from 155 Mops/s on one thread to 27 on two: 5.6 times slower the moment a second core writes the same line, and it stayed there (23 to 26). Leasing 64 numbers per fetch removed the contention (700 Mops/s), but **leased stamps do not follow real time**: a test shows a later call
  returning a smaller number than an earlier call on another thread, so they cannot be used as commit order. The 2,353 Mops/s single-thread figure is a local increment the optimizer reduced to almost nothing and means little.
  Four sharded counters and a per-thread clock with an id scaled with threads (469 and 144 Mops/s at 4); the clock is the slowest per call (about 28 ns, a clock read) and has no shared write.
- Version chains: a linked list reached the visible version in 3 ns when the snapshot was recent and 140 microseconds when it was older than all but one of 1,024 versions, because every hop is a cache miss (the chains were built round-robin so their nodes are far apart). The sorted array took 60 to 145 ns for any snapshot. A long-running transaction is what pays the list's cost.
- Lock table: one shard collapsed from 24 Mops/s on a thread to 3 on four (8 times slower); 256 shards kept 20.5. Sharding helps until the shard count passes the thread count: 64 to 256 shards gave 15 to 20 at 4 threads. A hot set of 64 keys cost the same as a uniform load here, because the lock is held for nanoseconds.

## On the MacBook Pro (Apple M4 Pro)

Apple M4 Pro (8 performance and 4 efficiency cores), 24 GB, macOS 27.0, rustc 1.98.1. Median of 3 runs; the machine was not quiet
(another process held one core at 100%, load 5 to 6), so the 10-thread column competes with it.

| Mops/s, 65,536 keys | threads | mutex | leaf RwLock | optimistic | retries per op |
|---|---|---|---|---|---|
| uniform, read only | 1 / 4 / 10 | 92 / 28 / 34 | 110 / 187 / 148 | 48 / 187 / 402 | 0 |
| uniform, 95% read | 1 / 4 / 10 | 88 / 27 / 27 | 107 / 273 / 140 | 47 / 175 / 341 | 0 / 0.0001 / 0.0006 |
| uniform, 50% read | 1 / 4 / 10 | 78 / 20 / 17 | 93 / 121 / 102 | 42 / 110 / 148 | 0 / 0.0002 / 0.005 |
| hot (80% on 1%), 50% read | 1 / 4 / 10 | 67 / 20 / 18 | 82 / 55 / 49 | 46 / 128 / 74 | 0 / 0.012 / 0.057 |

| Timestamps, Mops/s | 1 thread | 2 | 4 | 8 | 10 |
|---|---|---|---|---|---|
| one shared counter | 563 | 179 | 94 | 22 | 13 |
| leased blocks of 64 | 2,949 | 2,994 | 1,423 | 982 | 1,046 |
| four sharded counters | 568 | 1,118 | 2,256 | 549 | 410 |
| per-thread clock + id | 48 | 94 | 189 | 359 | 415 |

| ns per lookup, 4 M versions in all | 1 | 16 | 64 | 256 | 1,024 |
|---|---|---|---|---|---|
| list, snapshot older than every version but one | 11 | 379 | 3,840 | 25,202 | 102,193 |
| sorted array, oldest | 18 | 31 | 47 | 49 | 64 |

| Lock table, Mops/s, 1 M keys | 1 shard | 4 | 16 | 64 | 256 |
|---|---|---|---|---|---|
| 1 thread | 29 | 26 | 26 | 26 | 26 |
| 4 threads | 10 | 12 | 17 | 28 | 42 |
| 10 threads | 14 | 8 | 10 | 16 | 27 |

| Accepted reads with a torn record, 5 s each | 1 record | 64 records |
|---|---|---|
| both fences | 0 of 186 M | 0 of 2,136 M |
| no writer fence (`compare_exchange(Acquire)` alone) | 0 of 155 M | 0 of 2,191 M |
| **no reader fence** | **3.9 M of 329 M** | **1,223 of 2,434 M** |

- **The missing fence is real on this machine.** Without `fence(Acquire)` before the reader rechecks the version, about 1 read in 85 of one
  contended record was accepted with words from two different writes. The same code cannot fail that way in x86 hardware. The writer-side
  omission was not seen to fail in these runs, which is not evidence that it is safe: the model allows it, and `cb-dbperf-buffer-hotpath`
  had exactly that omission (now fixed).
- The optimistic lock scales to 402 Mops/s on 10 threads where the read lock falls back to 148 after its peak, and on one thread it is still the
  slowest (48 against 110): the linear scan of atomics, as on x86.
- One shared counter falls 45 times from 1 to 10 threads (563 to 13 Mops/s). Four sharded counters peak at 4 threads (one each) and fall once two
  threads share a counter across clusters.
- A mutex here is faster than on the VM when alone and collapses less; 256 lock shards give the best 4-thread rate (42), which no shard count holds at 10 threads.

## Not done

A real B+tree with splits (see `cb-bw-tree-latch-free` and the plan's other tree crates), lock coupling and `OLC` through a whole descent, waiting and deadlock detection, hardware timestamps (`rdtsc`, `cntvct_el0`), epoch reclamation for the version chains, and loom over the
optimistic protocol (the litmus run finds reorderings only when the machine happens to make them). See [DB_PERF_M4](../../../docs/cookbook/DB_PERF_M4.md).
