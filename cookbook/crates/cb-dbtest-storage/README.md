# cb-dbtest-storage

How to test a storage engine: a key-value store with a log and sorted files, an LSM tree under three compaction policies, and a
buffer pool. Every test runs against code that is already in this cookbook (`cb-mini-kv-store`,
`cb-lsm-compaction-strategies`, `cb-lru-k-replacer-disk-scheduler`), so you read the test and the system side by side.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-storage
```

## Reading order

| File | What it teaches |
|---|---|
| `src/lib.rs` | The workload type `KvOp`, its model (a `BTreeMap`), and `run_kv`, which applies a workload to the store and the model and compares every answer. |
| `tests/kv_model.rs` | Model-based testing with shrinking, a pinned regression, and a resource invariant (space is reclaimed, the log is emptied). |
| `tests/kv_crash_prefix.rs` | Cut the log at every byte; every cut must recover to a prefix of the writes. Then write again and restart. |
| `tests/kv_corruption.rs` | Flip a bit in any file: no panic, no phantom data. |
| `tests/lsm_differential.rs` | Three compaction policies must answer alike; a tombstone must never be dropped early. |
| `tests/buffer_pool.rs` | A model of the page cache, the pinned-page rule, and four threads on six frames. |

## Six shapes of storage test

### 1. A model, an operation generator, a shrinker

The store promises to behave like a sorted map. So the specification is a `BTreeMap`, and the test is:

```text
for each seed: generate 120 operations (put, delete, get, scan, flush, compact, reopen)
  run them on the store and on the map; compare every read
  on a mismatch: ddmin shrinks the sequence to the shortest one that still fails
```

Three details decide whether this finds bugs. First, **12 keys only**: with a thousand keys, a delete never meets the put it should
cancel. Second, **Reopen and Compact are operations**, not separate tests: bugs live in the order (put, flush, delete, flush,
compact, reopen), and no one writes that order by hand. Third, a **tiny flush threshold** (64 bytes) so that a 120-operation run
crosses dozens of flushes; the same run at 1 MiB never leaves the memtable. The test runs both.

When it fails, it prints the seed and the shrunk operations. You paste the shrunk list into a hand-written test (see
`a_hand_written_regression_stays_a_regression`) so the bug stays caught if the generator changes. This is how SQLite, RocksDB and
LevelDB keep regression tests: from memory, each fixed bug leaves a small named test behind.

### 2. Crash-prefix testing

A crash can happen between any two bytes of an append. The promise after recovery is not "everything" but "a prefix": the
store holds the state after the first k writes, for some k. The test builds the model state after each prefix, cuts the log at
**every** byte offset, opens, and checks the recovered scan equals one of those states. It also checks the cut reaches both the
empty state and the full one. Then comes the part people forget: write again after recovery and restart. A recovery that leaves
a torn tail in the file makes the next frame unreadable, and the second restart loses an acknowledged write.

### 3. Corruption testing: no panic, no phantom data

A flipped bit in a table or the log must not crash the process and must not produce a value that was never written. It may
produce an error, or lose the tail of the log. The test keeps the set of all values ever written per key, flips a random bit in a
random file 300 times, and asserts every returned value is in its key's set. It also asserts most flips are noticed (more than a
third; this run shows far more), so that a store with no checksums cannot pass by luck.

### 4. Differential testing across configurations

When two configurations must give the same answers, run both and compare; no model is needed for the comparison, though one is
used too. A compaction policy changes cost, never content. The second test is the LSM-specific bug: delete half the keys, then
write enough to push the data down through compactions; a tombstone dropped one level too early makes the old value reappear.

### 5. Resource invariants

An answer can be right while the engine leaks. After deleting 200 keys and compacting, the table bytes must be about zero, and a
flushed memtable must leave the log empty. These are assertions on cost, and they catch bugs that no read ever reveals: a log that
only grows, a compaction that keeps tombstones forever.

### 6. The cache: model, rule, threads

The buffer pool test has three parts. A **model** (a map of page to version) over 40 pages and 5 frames, where almost every access
evicts: a page read must equal the last version written, through eviction and write-back. A **rule** test: with every frame
pinned, a fetch must fail rather than steal a pinned frame. A **thread** test: four threads, six frames; whatever the interleaving,
a pinned page is the page asked for, is not torn, and its version never goes down for the thread that saw it.

## Worked example: why shrinking matters

Plant this bug in a toy map: `delete` removes only the newest version of a key. A random run of 60 operations fails with a
60-line trace. `ddmin` reduces it to `Put(k,a) Put(k,b) Delete(k) Get(k)`: four lines, and the bug is visible. (This is the test
in `cb-dbtest-kit/tests/kit.rs`.) Without the shrinker you would debug 60 lines; with it you read the bug.

## Break it yourself (mutation results)

I changed the system under test, one line at a time, and ran `cargo test --release -p cb-dbtest-storage`. Each row is a real run.

| Change | Where | Caught by |
|---|---|---|
| A tombstone in a table no longer shadows older tables (`if v.is_some()`) | `Store::get` | `store_matches_a_btreemap_over_random_workloads` |
| Compaction keeps tombstones (merge flag false) | `Store::compact_with` | `compaction_reclaims_space_and_flush_empties_the_log`; **the model test alone does not catch it**, because answers stay right |
| Scan upper bound inclusive | `Store::scan` | the model test |
| Flush does not reset the log | `Store::flush` | `compaction_reclaims_space_and_flush_empties_the_log` (first run of the suite let this one **survive**; the log-length assertion was added because of it) |
| Buffer pool does not write back dirty victims | `BufferPool::take_frame` | `pool_reads_back_the_last_write_across_evictions` and the thread test |
| `delete_page` ignores the pin count | `BufferPool::delete_page` | `a_pinned_page_cannot_be_deleted` (the process aborts on a double panic, which also counts as caught; first run: survived, test added) |

Two of the six survived the first version of the suite. That is the point of the table: a mutant that survives is a missing test.

## Real systems, mapped (from memory, UNVERIFIED against the sources)

| Idea here | In real systems |
|---|---|
| Model + random operations + reopen | RocksDB's `db_stress` runs random operations against an expected-state store and verifies reads; its crash test runs `db_stress` under `kill -9` loops and verifies after reopening. |
| Crash at every byte of the log | LevelDB has a fault-injection test that drops unsynced data; SQLite's crash tests use a test VFS that simulates losing or reordering unsynced writes. |
| Corruption must be detected | Paranoid-check options and block checksums in LevelDB and RocksDB; SQLite's fuzzers feed corrupt database files to the library. |
| Compare configurations | RocksDB tests run the same workload under many option sets; `db_bench` compares their cost, not their content. |
| Cache invariants | Buffer pool tests in teaching systems (CMU BusTub's grading tests) check pin counts and page identity the way `buffer_pool.rs` does. |

## Questions you should now be able to answer

1. Why does the model test use 12 keys, and what would 10,000 keys hide?
2. What does "crash-consistent" promise, in terms of a prefix of writes?
3. Why test a write after recovery, not just the recovered state?
4. What does "no phantom data" allow and forbid?
5. Why is the compaction-keeps-tombstones mutant invisible to a pure answer-comparing test, and what catches it?
6. A fetch returns `None` when every frame is pinned. Why is that a correct result and not a failure?
7. What is a mutation test, and what does a surviving mutant tell you?

## What this does not do

- No real power loss: the log is cut by the test, not by a kernel. `cb-crash-consistency-fault-fs` enumerates reorderings of
  unsynced writes; this crate does not.
- No concurrency inside the key-value store (it is single-threaded); only the buffer pool is hit by threads.
- The thread test checks invariants at the end of each access, not a linearizable history. See `cb-dbtest-transactions`.
