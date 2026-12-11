# cb-disk-btree-on-buffer-pool

A B+tree that lives on pages, not on the heap. Nodes are 256-byte pages, children are page ids, and every page reaches the
tree through a buffer pool that pins it, latches it and evicts it when the pool is full. It closes the gap the CMU 15-445
projects leave in this cookbook: `bplus_tree` is the algorithm in memory and `buffer_pool_clock` is the pool with no tree on
top. Here they are one thing, with latch crabbing and a write-ahead log.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-disk-btree-on-buffer-pool    # 20,000 keys through a 16-frame pool, delete half, "crash", recover
cargo test --release -p cb-disk-btree-on-buffer-pool   # unit tests, oracle, crash at every event, 8 threads, a real file
```

## Reading order

| File | What it holds |
|---|---|
| `src/page.rs` | The byte layout: header, 16-byte entries, `child_for`, decode/encode into a `Node`. Start here. |
| `src/storage.rs` | `Storage` (pages plus a log). `MemStorage` records every disk event so a test can replay a crash at any one; `FileStorage` is two real files. |
| `src/latch.rs` | A reader/writer latch that is not tied to a borrow, so guards can sit in a `Vec`. |
| `src/pool.rs` | Pin counts, CLOCK, dirty write-back, `ReadGuard`/`WriteGuard`, and the WAL-rule assertion before every page write. |
| `src/wal.rs` | One CRC-checked record of page images per operation. |
| `src/tree.rs` | Crabbing descent, split, merge/borrow, root change, the iterator, recovery, and `check()`. |
| `tests/oracle.rs` | `BTreeMap` as the oracle, five node sizes, a full invariant check after every operation. |
| `tests/crash.rs` | A crash at every disk event, three torn-tail variants each. |
| `tests/threads.rs` | Eight threads on interleaved keys; writers with readers and scanners. |

## The ideas worth being able to explain

**Safe nodes.** A child is *safe* if this operation cannot change its parent: an insert cannot split it (`n < max`), a delete
cannot underflow it (`n > min`). When a writer latches a safe child it releases every ancestor. Most operations hold one or two
latches at the end, and the root's latch is held only briefly. The meta page is the root's parent, so a root split or collapse
needs no special case.

**Pin versus latch.** A pin says "do not evict this frame"; a latch says "do not touch these bytes while I do". Guards take
both and release both, in that order, on `Drop`.

**Why iterators reseek.** A leaf's next pointer is only trustworthy while you hold the leaf. After you let go, a split can put
a new leaf between it and its old neighbour, and a merge can free the neighbour. So an iterator copies one leaf, remembers the
last key, and descends from the root again for the next batch. Moving right *while holding* a leaf is safe, and uses `try_read`
because a merge latches siblings from the other side.

**Recovery.** One record per operation holds the images of every page it changed. The record is synced before the latches are
released, so a page that can be evicted is always covered by a durable record; the pool asserts this. Recovery replays images
newer than the on-disk page LSN and then empties the log, so it is idempotent. A torn tail fails its CRC and the operation it
belonged to never happened.

## What this does not do

- Keys and values are fixed `u64`. Variable-length keys need a slotted page, prefix compression and a different split point
  (split by bytes, not by count); the algorithm is unchanged.
- No optimistic descent. Every writer latches exclusively from the root until it finds a safe node. Taking shared latches down
  and retrying pessimistically only when the leaf turns out unsafe (Bayer and Schkolnick's second protocol, used by most
  engines) cuts the contention on upper levels. See `optimistic_lock_coupling_btree` for the version-number variant.
- One log record per operation, one global log lock, a sync per operation. Real engines group commits and log deltas.
- Pages carry no checksum, so a torn page is repaired but not detected. Repair works because the log holds a whole image of
  every page changed since the last checkpoint: recovery rewrites those pages without trusting what is on disk, which is what
  PostgreSQL's full-page writes and InnoDB's doublewrite buffer buy. A page changed before the last checkpoint is trusted, since
  the checkpoint syncs the file before it empties the log. `cb-crash-consistency-fault-fs` tests exactly this with 64-byte
  sectors; it also found that `FileStorage::open` never synced the directory, so a crash could lose `wal.log` itself.
- No free-space map: freed pages go on an in-memory list rebuilt by scanning the file at open.
- Latches are not fair; a stream of readers can starve a writer.
