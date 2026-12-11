# cb-wisckey-kv-separation

A log-structured merge tree (LSM) writes every byte several times. It writes it to the log, to a level-0 table, and again each time a
compaction moves it down a level. For a 1 KB value that is gigabytes of disk traffic for each gigabyte stored, and most of it is
rewriting values that no query has asked about. WiscKey (Lu et al., FAST 2016) noticed that compaction needs the *keys* in sorted order and
has no reason to touch the values. So it stores the values somewhere else, in an append-only **value log**, and keeps only keys and
pointers in the tree. This crate builds that store next to the ordinary one, from the same parts, so the numbers compare.

What you pay is the other half of the lesson: a range scan turns into random reads, the value log needs its own garbage collector, and
there are now two structures to recover. Each gets a chapter and an experiment below.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-wisckey-kv-separation    # five experiments, ending in "all assertions passed"
cargo test --release -p cb-wisckey-kv-separation   # 12 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/vlog.rs` | `Vlog`: checksummed records, `append`, `read`, `sync`, `discard_before` (reclaim the tail), `crash`. |
| `src/lsm.rs` | `Lsm`: memtable, tiered level 0, sorted levels, whole-level merges, tombstone dropping, merged `scan`. Counts bytes. |
| `src/db.rs` | `Db`: `put`, `delete`, `get`, `scan`, `gc_chunk`, `crash`, `recover`. `Options.threshold` selects the shape. |
| `tests/store.rs` | The store against a `BTreeMap`, crashes with torn tails, crashes inside garbage collection, the four measured claims. |

## Part 1: where the write amplification comes from

Count the writes for one value in a leveled LSM tree with growth ratio *T* and *L* levels:

* once into the write-ahead log (so it survives a crash before the memtable is written);
* once when the memtable is flushed into a table;
* once for each level it passes, because a compaction rewrites the sorted run it merges into, and the lower level is about *T* times bigger
  than the upper one (so moving a byte down costs up to *T* bytes of rewriting, about *T*/2 on average).

With a 1 KB value and *T* = 10, the value is copied tens of times in a large store. The key is copied just as often, but the key is
8 to 40 bytes. Separate them and the tree's compactions move only keys and 12-byte pointers.

## Part 2: the design

```text
  put(k, v) ──►  value log:  [k][put][len][v][crc] ──► appended at the head, synced
            └──►  memtable:   k ──► Ptr{offset, len}        (or Inline(v) if v is smaller than the threshold)
```

A **record** in the log is `[key: 8][kind: 1][length: 4][value][crc: 4]`, and a pointer is the record's offset and the value's length.
The tree entry is 9 bytes of key and tag plus 12 of pointer, 21 bytes whatever the value size.

The log has **two jobs**. It is the **write-ahead log**: a put is durable when its record is synced, and recovery rebuilds the memtable
from it. And it is the **home of the values**. The same write does both, so a separated value is written once, not once to a WAL and once
to the log. The baseline writes the value to its WAL too, and the experiment charges it for that.

`Options.threshold` selects the shape:

| threshold | The tree holds | Notes |
|---|---|---|
| `usize::MAX` | the value, inline | the baseline LSM. The log is only a WAL: nothing points into it, so it can be truncated after each flush. |
| `0` | a pointer to every value | WiscKey as published. |
| e.g. 24, or 1 KB | pointers for large values, values inline for small ones | what Badger, BlobDB and Titan do. A pointer saves nothing if the value is smaller than the pointer. |

### Experiment 1: write amplification

30 MB of puts with random keys (so each lands at a random place in the tree), memtable 1 MB, level 1 holds 8 MB, ratio 10. "WA" is all bytes written to
tables and the log, over the bytes the user supplied (key plus value):

| value | store | tables | value log | total | WA | levels | tree size |
|---|---|---|---|---|---|---|---|
| 128 B | inline | 123.4 MB | 32.0 MB | 155.4 MB | 5.2x | 3 | 31.1 MB |
| 128 B | WiscKey | 8.8 MB | 32.0 MB | 40.8 MB | 1.4x | 2 | 4.6 MB |
| 1024 B | inline | 122.5 MB | 30.3 MB | 152.8 MB | 5.1x | 3 | 30.1 MB |
| 1024 B | WiscKey | 0.6 MB | 30.3 MB | 30.9 MB | 1.0x | 1 | 0.6 MB |
| 4096 B | inline | 122.6 MB | 30.1 MB | 152.7 MB | 5.1x | 3 | 30.0 MB |
| 4096 B | WiscKey | 0.2 MB | 30.1 MB | 30.2 MB | 1.0x | 1 | 0.2 MB |

Read the table in three steps. **The tables shrink with the value size and the work does not**: the baseline writes about 122 MB of tables whatever the value
size, four times the data, since it rewrites everything. WiscKey's tables are the keys, so they are 8.8 MB at 128 B values (many small
entries) and 0.2 MB at 4 KB (few, so the table is nearly nothing). **The log is the same in both**, 30 MB for 30 MB of data. And so the total for
WiscKey is the data written once plus a rounding error: 1.0 times for 1 KB values and larger. The second-to-last column shows a
side effect the paper stresses: the tree shrinks from 30 MB to 0.6 MB, so it has one level and could sit in memory.

**These ratios understate the effect on a large store.** At 30 MB the baseline has three levels. Its WA grows with the number of levels,
so a store of hundreds of gigabytes has more. The FAST paper reports much bigger gaps on its multi-gigabyte loads; I could not read the paper
here and I give no figure for them. My model also merges whole levels at a time, not file by file, so the baseline's absolute figure is
not a RocksDB figure.

> **Aside: why the small value shows less.** At 128 B the pointer (21 bytes) is a sixth of the entry. Separating saves WA by a smaller
> factor, 1.4 against 5.2, and the cost (a random read per value, Part 3) stays the same. This is why every production system has a
> threshold and the original paper's "separate everything" is the exception.

## Part 3: reading

**A point read** reads the tree, finds a pointer, and reads one record from the log. Experiment 2 (20,000 keys, 5,000 random gets):
the baseline reads 0 blocks from the log (the value was in the table); WiscKey reads **1.24** 4 KiB blocks per get, 1 for a record inside a
block and 2 when it straddles a boundary. One extra random read per get is the price. In exchange the tree is small enough that
its upper levels are cached, so the reads that remain may find the tree in memory (which this crate does not model: it counts value-log
blocks and no cache).

**A range scan** is where the design hurts. The tree yields keys in order, but their values are in the log in **insertion order**. If you
loaded the keys in sorted order the values are contiguous; if you loaded them at random they are scattered.

Experiment 3: 20,000 keys of 1 KB, a 200-key scan, counting read requests to the value log (one request is a run of adjacent blocks):

| | each pointer read as met | pointers sorted by offset first |
|---|---|---|
| inline (the baseline) | 0 | 0 |
| WiscKey, loaded in key order | 200 | **1** |
| WiscKey, loaded at random | 200 | 184 |

The baseline's scan reads one run of contiguous table bytes. WiscKey after an in-order load reads one run too, if it is clever enough to sort: 1 request,
against 200 for naive. After a random load the scan is 184 random reads, and sorting recovers only 16 of them. The paper's remedy is
**parallel prefetching**: an SSD serves many random reads at once, so issue them together. This crate counts the requests but does not run them
concurrently, so the cost on the right is real but the remedy is not built.

The unit test `neighbouring_blocks_are_read_as_one_request` makes each record exactly one block long, so 50 records are 50 adjacent blocks, and requires one request. The
first version of the suite had a weaker test that did not notice when I broke the merging; this one did.

> **Aside: scans make the case for a threshold, again.** A scan of 200 small values that live inline reads the table once. Keeping small
> values inline means the cases where a scan is most likely (many small rows, range-structured keys) are exactly the cases that
> pay nothing.

## Part 4: garbage collection

Overwrites and deletes leave dead records in the log. The tree stops pointing at them but nothing removes them. In a baseline LSM
compaction removes the dead versions as a side effect of merging. Here the log needs its own collector.

`gc_chunk` takes the **tail** of the log (the oldest data) and for each record asks the tree one question: do you still point at **exactly this offset**?

```rust
let is_live = r.kind == Kind::Put && matches!(self.lsm.get(r.key), Some(Entry::Ptr { off: o, .. }) if o == off);
```

If yes, the record is live: it is appended again at the head, and the tree is updated to point at the copy. If not (the key was overwritten,
deleted, or its value is inline), the record is garbage. Then the tail moves past the chunk and the space is released.

Three details carry the correctness, and each has a test:

1. **Compare offsets, not just keys.** "The tree has a pointer for this key" is not enough: it may point at a newer record. Copying the
   old record and updating the tree would then **replace a newer value with an older one**. The mutation table has it: both variants
   fail the crash tests and the GC tests.
2. **Order.** Copy the live records and sync, then update the tree, then move the tail. A crash after the copies and before the tree
   update leaves duplicates: harmless, the log has both and recovery takes the later one. A crash after the tree update and before the tail moves leaves
   the old space unreclaimed: harmless, the next collection retries. `garbage_collection_survives_a_crash_at_every_step`
   crashes at both points, recovers, checks every key, and runs more collection.
3. **Never collect past the flush point.** The tree update lives in the memtable, which is volatile. Records above `flushed_head` are the only
   durable copy of memtable data, so collection stops at the flush point; the live copies it appends go *after* that point, where
   recovery will find them.

**Experiment 4.** 20,000 keys of 1 KB, written once in order, then 100,000 random overwrites, collecting whenever the log exceeds twice the live data:

| workload | user data | log written | GC copied / freed | log size | live data |
|---|---|---|---|---|---|
| uniform keys | 123.8 MB | 146.4 MB | 21.5 / 104.9 MB | 41.5 MB | 20.8 MB |
| 90% of writes to 10% of keys | 123.8 MB | 193.5 MB | 68.6 / 152.2 MB | 41.4 MB | 20.8 MB |

Two numbers per row: the log never grows beyond twice the live data (the bound the loop enforces), and collection costs extra writes. In the uniform case it found a
fifth of what it scanned to be live, so GC added about 17% to the log traffic. In the skewed case **it got worse**: 45% of the scanned bytes were live
and GC added about 55%. The reason is that a tail collector looks at the *oldest* data first. The 90% of keys that are never overwritten were written
in the first pass, so they are at the tail, live, and each pass over the log copies them again to the head. Hot data dies quickly and
cold data survives, so a collector that ignores age keeps recopying the cold part.

The fix in production systems is to pick what to collect by its measured garbage, not by its age (a blob file that is mostly garbage is cheap to
collect), and to separate hot from cold. RocksDB BlobDB, Titan and Badger all do some version of it; my description of each is from memory (UNVERIFIED), and
this crate has only the FIFO collector.

## Part 5: recovery

The tree's tables survive a crash; the memtable does not. Recovery replays the log from the **flush point** (`flushed_head`, stored with the tables) to
the end, inserting each record into a fresh memtable:

```rust
while let Ok(r) = db.vlog.read(off) {            // stops at the first record that is cut short or fails its checksum
    let e = match r.kind { Kind::Delete => Entry::Tomb, Kind::Put => db.entry_for(off, &r.value) };
    db.lsm.put(r.key, e);
    off = r.next;
}
db.vlog.truncate_to(off);                        // the torn tail was never acknowledged
```

**A put is durable once its record is synced**, and recovery restores exactly that: every synced record, then however many unsynced bytes
survived, ending cleanly at the first torn record. The test `a_crash_loses_only_the_unsynced_tail_and_recovery_replays_the_log` runs 40 seeds
for each of three thresholds, five crash rounds each, interleaved with flushes and garbage collection, cutting the log at a random byte. It
computes what must survive (every operation whose record ends within the surviving bytes) and checks every key and a scan against it.
Every flush syncs the log first, so a table never points at a record that could still be lost; the mutation that removes that sync fails this test.

**Experiment 5.** 30,000 puts of 1 KB with a 64 KB memtable, then 300 more, then a crash: the log is 31.2 MB, recovery replays **2.0 MB (6.4%)**.
Recovery work depends on the memtable, not on the database. One caution: the memtable's limit is in *tree bytes*, and a WiscKey tree entry is
21 bytes for a 1 KB record, so the log between flushes is about 50 times the memtable's limit. The baseline's memtable holds the values,
so its replay is the size of the memtable. Same limit, much more to replay: the knob that is a memory limit for an LSM tree is also a recovery-time limit here.

## Asides

> **Aside: a tombstone does not need the log to survive compaction.** A deleted key's tombstone is dropped when it reaches the bottom
> level. The older put's pointer was dropped in the same merge, so nothing points at the old record, and collection frees it. Recovery
> replays only the records after the flush point, so the old put is never seen again. `tombstones_are_dropped_at_the_bottom_and_stay_dead`
> crashes after the tombstone has been dropped and checks the key stays deleted.

> **Aside: the value log is why "write-ahead log" is not a separate cost.** In the baseline the WAL and the tables are two writes of the value. With
> separation the log is both. The real systems differ here: RocksDB's BlobDB writes the value to the WAL at put time and to a blob file at
> *flush* time, so it pays twice, and its advantage over the baseline is in the compactions only. This crate follows the WiscKey paper's single-log design.

> **Aside: SSDs changed the answer.** On a spinning disk a random read for every scanned value would be unbearable (milliseconds each), and the
> original LSM trade of sequential writes for random reads was right. On an SSD, random reads are cheap and parallel while write volume wears the
> device, so trading write amplification for read amplification is a good deal. The title of the paper, "SSD-conscious", says exactly that.

## Real systems, mapped

| This crate | WiscKey (paper) | RocksDB BlobDB | TiKV Titan | Badger |
|---|---|---|---|---|
| `Vlog` | the value log | blob files | blob files | the value log |
| `threshold` | none: every value separated | `min_blob_size` | `min_blob_size` | `ValueThreshold` |
| log as WAL | yes | no: the WAL is separate | no | yes |
| `gc_chunk` | scan the tail, ask the tree | during compaction, by blob file age | by the discardable ratio of each file | by sampled discard statistics |
| `recover` | replay from the head recorded in the tree | replay the WAL | replay the WAL | replay the log from the last flushed point |
| `scan` with `Sorted` | parallel prefetch with a thread pool | `readahead` and async IO (UNVERIFIED) | `titan.blob_run_mode`, scan readahead (UNVERIFIED) | prefetch values (UNVERIFIED) |

Everything outside the first column is from memory. I could not read the four systems' source or documentation from the build container.
Treat the table as a map of where each idea lives, and check the setting names before relying on them.

## Break it yourself

Make each change, run `cargo test --release -p cb-wisckey-kv-separation`, and see what fails. I made each and saw the failures listed.

| Change | Where | What fails |
|---|---|---|
| Garbage collection treats every put as live | `Db::gc_chunk` | The crash and collection tests (stale values overwrite newer ones). |
| Garbage collection checks that the key has a pointer, not that it points here | `Db::gc_chunk` | The same three tests. |
| Garbage collection may pass the flush point | `Db::gc_chunk` | The reclaim test (the invariant) and the crash test (unflushed data is lost). |
| `flush` does not sync the log first | `Db::flush` | The crash test (a table points at a lost record). |
| Recovery ignores delete records | `Db::recover` | The crash test (deleted keys come back). |
| Recovery replays from the tail instead of the flush point | `Db::recover` | The recovery-work test (it replays the whole log). |
| Merge prefers the older version of a key | `lsm::merge` | Four tests, including the comparison with `BTreeMap`. |
| Level-0 merge always drops tombstones | `Lsm::compact_l0` | The `BTreeMap` comparison and the crash test (a delete stops hiding the older value). |
| Log reads skip the checksum | `Vlog::read` | Only `log_records_round_trip_and_catch_damage`. The crash model cuts the log cleanly, so a torn tail is caught by the length check without a checksum. A model that left garbage bytes at the tail would need more. |
| The sorted scan does not merge adjacent blocks | `Db::scan` | Only `neighbouring_blocks_are_read_as_one_request`, which I added after this mutation passed the first suite. |

## Questions you should now be able to answer

1. Why does a value get rewritten at every level of an LSM tree, and what does separation change?
2. Why is the value log both the write-ahead log and the value store, and what does that save?
3. Why does the threshold exist, and what is a pointer's break-even size?
4. A point read costs how many log reads after separation? Why is 1.24 and not 1 the average?
5. Why does a range scan after a sorted load cost one request, and after a random load almost one per key?
6. Why sort the pointers of a scan, and what does a parallel prefetch add?
7. How does garbage collection decide that a record is live, and what goes wrong if it only compares keys?
8. In what order does garbage collection copy, update the tree, and move the tail? What does a crash between each pair leave?
9. Why must collection stop at the flush point?
10. How much of the log does recovery replay, and what sets it?
11. Why does a skewed workload make a FIFO collector copy more?
12. Why is separation a better trade on an SSD than on a disk?

## What this does not do

- **Parallel reads.** Scans count their requests but issue them one at a time. The paper's prefetching, and what it gains, are not measured.
- **A cache.** No block cache or tree cache. The claim that a small tree stays in memory is an argument, not a measurement.
- **A realistic LSM.** Whole-level merges, one sorted run per level, no per-file compaction, no bloom filters, no partial merges, no leveled-file
  picking. The baseline's absolute write amplification is a property of this model.
- **Smarter garbage collection.** FIFO from the tail only. No discard statistics, no hot and cold separation, no collection triggered by compaction.
- **Concurrency.** One thread. Real stores collect in the background while writers run, and the race between a collector copying a record and a
  writer overwriting the key is what makes the offset comparison necessary in the first place; here it cannot happen.
- **Real files.** The log and the tables are in memory. There is no `fsync`, no hole punching, no file size limit, no manifest.
- **Torn writes beyond truncation.** A crash cuts the log at a byte; it does not leave garbage after the cut.
- **Transactions, snapshots, iterators over a moving store.** Not here.
