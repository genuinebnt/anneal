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

## A worked example: watch the tree grow and shrink

Take the smallest legal nodes (`Params::new(3, 3)`: a leaf holds at most 3 entries, an inner page at most 3 separators) so that
every rule fires within a few operations. `BTree::dump()` prints one line per page. Keys are `k`, values `10k`. Page 0 is the
meta page, so the first leaf is page 1.

```text
insert 10, 20, 30        leaf p1: [10=100 20=200 30=300] -> p0         the root is a leaf; "-> p0" means no next leaf

insert 40                the leaf would hold 4 entries, so it SPLITS: left keeps 2, a new page p2 takes 2,
                         and the first key of the right half (30) is copied up into a new root p3.

    inner p3: keys [30] children [p1 p2]
    leaf  p1: [10=100 20=200] -> p2
    leaf  p2: [30=300 40=400] -> p0

insert 50, 60, 70, 80    p2 splits (new p4), then p4 splits (new p5); each split adds one separator to p3:

    inner p3: keys [30 50 70] children [p1 p2 p4 p5]       keys < 30 in p1, 30..49 in p2, 50..69 in p4, 70+ in p5
    leaf p1 [10 20]  p2 [30 40]  p4 [50 60]  p5 [70 80]

remove 80                p5 is left with [70], below the minimum of 2. Its sibling p4 has [50 60]; together they
                         fit in one leaf (3 <= 3), so they MERGE into p4, p5 is freed, and the separator 70 leaves p3:

    inner p3: keys [30 50] children [p1 p2 p4]             p4: [50 60 70]

remove 70, remove 60     p4 is down to [50] and merges into p2 the same way; the root keeps 1 separator:

    inner p3: keys [30] children [p1 p2]                   p2: [30 40 50]
```

Three things to notice. A leaf split *copies* the separator up (the key stays in the leaf, because leaves hold the data); an inner
split *moves* it up (the key leaves both halves, because inner keys are only signposts). A merge is the reverse of a split and
is chosen over borrowing only when both nodes fit in one page. And page ids are stable: nothing in the tree is a pointer, so
`p5` can be freed and its id handed to the next split. `tests/oracle.rs` pins this exact output, so the page above cannot drift
from the code.

## A worked example: one insert, latch by latch

Four threads, tree height 3 (root R, inner I, leaf L). Thread A inserts into a leaf that is not full; thread B inserts into a
leaf that is.

```text
 A: write-latch meta, write-latch R.     R has room (n < max), so a split below cannot reach it: release meta.
 A: write-latch I.                       I has room: release R. A now holds only I.
 A: write-latch L.                       L has room: release I. A holds only L, inserts, logs, releases L.

 B: write-latch meta, R, I, L.           Each had room except L, which is full.
    R, I safe => meta and R released.    B keeps I and L. L splits; the new separator goes into I (still latched), which has room.
```

Most inserts end holding one latch, and the root is latched only for the instant it takes to decide. A full node is what forces a
thread to keep its parent, and a full parent forces it to keep the grandparent, so a split that cascades to the root keeps
the meta page latched, which is exactly what lets the root change without a special lock. Readers go the other way: they latch the
child *before* dropping the parent, so no writer can slip a split between "I chose this child" and "I reached it".

## A worked example: recovery, step by step

```text
 op 17  insert key 9      changes leaf p6 and splits it into p6 + p11, and adds a separator to p3
        the tree appends ONE record: lsn 17, images of p3, p6, p11   -> log_append, log_sync   (this is the commit)
        latches released; p3, p6, p11 are dirty in the pool, nothing is on the data file yet
 ...    the pool evicts p6: it asserts page lsn (17) <= durable lsn (17), then writes p6.      (the WAL rule)
 CRASH  p11 and p3 were never written; p6 was.
 open   read the log: record 17 is intact (its CRC matches), so apply its three images in log order.
        p6 is rewritten (harmless), p3 and p11 appear. Sync pages, empty the log. The tree equals "after op 17".
 torn   had the crash cut record 17 in half, its CRC would fail: the record is ignored and op 17 never happened.
```

The invariant to be able to say aloud: *a page may reach the data file only after the log record that changed it is on disk.*
Everything else follows. Because a record holds whole pages, redo needs no undo and replaying it twice changes nothing.

## Asides

- **Why the leaf level is a linked list, and why this iterator ignores it.** The next-leaf pointer makes a range scan sequential. But
  a pointer is only valid while you hold the leaf; the moment you release it, a split can slip a new leaf in between. So the iterator
  copies one leaf, remembers the last key, and descends from the root again. It costs a descent per leaf; PostgreSQL pays the same cost
  differently (it re-checks the right sibling's high key and "moves right" under its Lehman-Yao protocol).
- **Why 14 entries per page, not 140.** The tiny page is for the tests: 3,000 keys make a tree five levels deep, so splits, merges and a
  root change happen constantly. The code is identical for 8 KiB pages; only `PAGE_SIZE` changes. Real fan-out is the reason a
  B+tree of a billion keys is four levels deep.
- **Fill factor.** A node splits in half, so after random inserts pages average about 69% full (ln 2). Bulk loading (see
  `btree_bulk_load_prefix_compression`) packs leaves to 90%+ when the data arrives sorted.
- **Underflow is optional in production.** PostgreSQL's btree only deletes a page when it is entirely empty and tolerates
  half-empty pages: merging is the hardest code to make concurrent, and space is cheap. This recipe merges eagerly because the
  CMU course and most interviews ask for it.
- **The meta page trick.** Treating the root pointer as an entry on page 0 means "the root changed" is an ordinary page update
  under an ordinary latch, logged by an ordinary record. SQLite's page 1 and PostgreSQL's btree metapage do the same.

## Real systems, mapped

| This recipe | PostgreSQL | InnoDB | SQLite | LMDB |
|---|---|---|---|---|
| Leaf and inner pages | `nbtree` pages, Lehman-Yao right-links | clustered index pages in a tablespace | b-tree pages, page 1 is the header | copy-on-write pages |
| Pin plus latch | buffer pin plus content lock | buffer block plus page latch (`rw_lock`) | no latches: one writer | none: readers use snapshots |
| Crabbing | lock coupling with right-links, one lock held while moving | latch coupling, optimistic first then pessimistic | not needed | not needed |
| WAL of page images | WAL with full-page writes after a checkpoint | redo log (physiological) and a doublewrite buffer | rollback journal or WAL file | none: a new root page is the commit |

## Try it yourself

1. In `tree.rs`, change `descend_write` so a node is never safe (`let safe = false;`). All tests still pass. What does it cost?
   (Nothing breaks: every writer holds every latch from the meta page to its leaf, so writers run one at a time. Crabbing is a
   performance rule, not a correctness rule. Count the latches a writer holds to see what it buys.)
2. In `insert`, release the parent latch *before* splitting the child. Which test fails first, and with what message?
   Predict first, then run `tests/threads.rs`; the tree check names the broken rule.
3. Delete the `sync` call in `Wal::commit`. Does any test fail? (No: `MemStorage` never loses synced data. Then run
   `cb-crash-consistency-fault-fs` against `FileStorage`: that is the tool for this question.)
4. Make `min_leaf` return `leaf_max` instead of `leaf_max.div_ceil(2)`. Run it: `check` reports `page 2: 2 keys under the minimum 3`, the rule you just broke.
5. Add `range_rev` that walks leaves right to left. What does a left-moving `try_read` have to be careful about?

## Questions you should now be able to answer

- Why is an insert into a full leaf not allowed to release the parent latch? *Because the split pushes a separator into the
  parent.*
- Why does a delete need the sibling latched, and why is taking it after the parent safe? *Merges change the parent and the
  sibling; the parent is already held, so no other writer can be on the way to the sibling.*
- What do the pin count and the latch each protect? *The pin: that the frame is not reused. The latch: that the bytes are not
  being changed while read.*
- Why can the pool write a dirty page at any time? *Because the log record that changed it is already on disk; the pool asserts it.*
- How would you make this crash-safe without a log? *Copy on write: never overwrite a live page, write new ones, then atomically
  change the root pointer (LMDB, redb). Cost: write amplification up the path.*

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
