# cb-cow-btree

A B+tree that never overwrites a page a committed version can reach. That one rule removes the write-ahead log, removes recovery,
and gives readers free snapshots. It is the design inside LMDB, redb and BoltDB, and a good way to see how a database can be crash
safe with almost no machinery. The price is write amplification and a freelist that must know who is still reading.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-cow-btree     # path copy, reader isolation, and a crash at every point of a 12-commit workload
cargo test --release -p cb-cow-btree
```

## Reading order

| File | What it holds |
|---|---|
| `src/disk.rs` | A page file with an explicit `sync`, a trace of every write, and `crash_at`, which rebuilds the file as a crash would leave it. |
| `src/tree.rs` | Node encoding, the meta page, `Db::open`, `Db::write` and its commit, `Txn::put` and `delete`, snapshots, the freelist, `check`. |
| `src/crashtest.rs` | Replays a workload's trace, crashing at every point with several subsets of unsynced writes and torn writes. |
| `tests/` | `oracle` (against `BTreeMap`), `snapshots` (readers and page reuse), `crash`. |

## The idea in one picture

Pages are 256 bytes. A leaf holds up to 15 `(key, value)` pairs, a branch up to 15 `(separator, child)` pairs. Take a tree of height 3:

```text
           root R
          /       \
      branch B1    branch B2
     /   |   \       |
   L1   L2   L3      L4         update key 500, which lives in L2
```

The update does not touch L2. It writes a new leaf `L2'`, then a new branch `B1'` that points to `L2'` and to the unchanged `L1`
and `L3`, then a new root `R'` that points to `B1'` and the unchanged `B2`. The old `R`, `B1` and `L2` are untouched, so
anyone holding `R` still sees the old tree. Only after `R'` is safely on disk does one small write change which root counts.

`main.rs` measures it on 1000 keys: the tree has height 3, and updating one key writes 5 pages (three for the path, one freelist
page, one meta page). A B+tree with a write-ahead log would write one leaf page plus a log record. That gap is the write
amplification of copy-on-write: `height × page size` per update.

## The commit, and why a crash cannot break it

Pages 0 and 1 are both meta pages. Each holds `(magic, txid, root, freelist head, page count, checksum)`. Transaction number `t`
writes its meta page to page `t % 2`, which holds the version from two commits ago and is not needed any more.

```text
 commit of txid 7
   write every new tree page and the new freelist pages  (to pages no committed version uses)
   sync                          <- first barrier: the new version is complete on disk
   write meta page 1             <- txid 7 is odd; page 0 still holds txid 6
   sync                          <- second barrier: the commit is durable
```

Opening a file reads both meta pages, discards a page whose magic or checksum is wrong, and takes the one with the larger txid.

Tree and freelist pages carry a checksum too (header bytes 4 to 8). `Db::open` then walks the whole tree and the freelist and checks every page before trusting it, so a damaged file is an error at open, never a panic later. The testing recipe `cb-dbtest-indexes` flips every bit of every page to prove it.
There is nothing to replay. `crashtest.rs` shows why this is enough, by crashing at every operation of the trace:

| Crash point | What is on disk | Opens to |
|---|---|---|
| Before the first barrier | Some of the new pages, any subset. Page `t % 2` still holds the old meta. | The previous version; the stray pages are unreachable. |
| Between the barriers, meta write not landed | All new pages, old meta. | The previous version. |
| Meta write torn (a prefix of the page) | The checksum fails, so the page is ignored. | The previous version. |
| Meta write landed in full, sync not yet run | New meta valid. | The new version. That is allowed: a commit whose meta page is complete is committed. |
| After the second barrier | Everything. | The new version. |

The run in `main.rs`: 24,395 crash states over 12 commits, 24,247 open to the previous commit and 148 to the one in flight, and none to
anything else. Every opened file also passes `Db::check`.

## Worked example: the freelist and the reader that holds it up

A page that a new version no longer uses cannot be recycled at once. Two kinds of reader may still need it: a snapshot reader that
began earlier, and recovery itself, which falls back to the previous version if the new commit does not finish.

The rule (`Txn::alloc`): a page that transaction `T` made unreachable (it replaced the page) goes on the freelist tagged `T`. A later
write transaction may reuse it only when `T` is already committed **and** no reader holds a version older than `T`.

`tests/snapshots.rs` runs this. A reader takes a snapshot at version 1 of a 200-key tree. The writer then rewrites all 200 keys 59
times. The numbers from `main.rs`:

```text
reader at txid 1 still sees key 77 = Some(1); the writer is at txid 60 (key 77 = Some(60))
file 1985 pages, 1831 of them on the freelist but pinned by the reader
```

Each commit copied about 30 pages, none of which could be reused while the reader lived, so the file grew from about 140 pages to
about 2000. Dropping the reader and running 60 more commits leaves the file at 1988 pages: the freelist is consumed as fast as
it is filled, so the file stays flat. It does not shrink; LMDB behaves the same way, which is why a long-lived read transaction is a
known way to bloat an LMDB file.

## Asides

**Why there are no sibling pointers.** A classic B+tree links leaves so a range scan can walk sideways. Here that would be fatal:
changing a leaf means copying it, and its left neighbour holds a pointer to it, so that neighbour must be copied, and its
neighbour, and so on across the whole level. So there are none, and `range_from` is a depth-first walk that skips children outside
the range (LMDB keeps a cursor stack for the same reason).

**Why a page made in this transaction is rewritten in place.** Nobody can see a page that the open transaction created, and it is
not on disk in any committed version. So `release` puts it on a local list and `alloc` hands it out again at once. Without
this, writing 40 keys into one leaf in one transaction would copy that leaf 40 times.

**Why the freelist pages are not tagged with a transaction.** Readers hold tree roots and never the freelist, so an old freelist
page is garbage the moment the next commit's freelist is durable. They are tagged 0, "reusable by the next transaction", and the new
freelist is written into such pages. Tagging them like tree pages made the file grow without bound in an earlier version of this
code: every commit appended a new freelist and an old reader pinned all the old ones.

**Why `Db::check` accounts for every page.** After each transaction in the tests, every page of the file must be exactly one of:
a meta page, in the current tree, on the freelist, or a page of the freelist's own chain. A page in none is a leak, in two is a
double use. The first version of the code leaked pages that were made and discarded inside one transaction, and this check found it.

**No rebalancing on delete.** A leaf that becomes empty is removed from its parent, and a root with one child is replaced by that
child. Underfull but non-empty nodes are left alone. Real implementations merge or borrow; the structure stays correct without it.

## Real systems, mapped

| Idea here | In real systems |
|---|---|
| Two alternating meta pages with a checksum | LMDB's two meta pages; redb and bbolt use the same scheme (details differ). |
| Path copy and no write-ahead log | LMDB, bbolt, redb; CouchDB's append-only B-tree writes the copy at the end of the file instead of reusing pages. |
| Snapshot reader holding a txid | LMDB's reader table in shared memory; its `MDB_MAP_FULL` after a stuck reader is the file bloat shown above. |
| Freelist reused only past the oldest reader | LMDB's free database keyed by txid; bbolt's freelist with pending pages. |
| Single writer | LMDB and bbolt allow exactly one write transaction at a time. Readers never block it. |
| Copy-on-write metadata | Btrfs and ZFS use the same trick on disk blocks, with the superblock as the meta page. |

The right column is from memory of those projects' designs, not checked against their source here.

## Break it yourself

Make each change, run `cargo test --release -p cb-cow-btree`, and see what fails. I did each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Reuse a page without checking readers: drop `&& *t <= self.oldest_reader` | `Txn::alloc` | `a_reader_keeps_its_version...` fails: the old reader sees a page overwritten by a newer version. |
| Remove the first `self.disk.sync()` in `Db::write` | `Db::write` | `every_crash_point_opens_to_a_committed_version` fails: a meta page can land before the pages it points to. |
| Accept a meta page without checking the checksum | `decode_meta` | `a_torn_meta_page_is_rejected...` fails. |

## Questions you should now be able to answer

1. Why can this tree skip the write-ahead log, and what does it pay instead?
2. Why two meta pages, and why alternate by transaction parity?
3. Why must the first barrier come before the meta write?
4. A reader opened a snapshot an hour ago. What happens to the file, and why can the freelist not simply reuse the pages?
5. Why can a COW B+tree not link its leaves?
6. How many pages does updating one key write in a tree of height 4?
7. Why can a page created inside the current transaction be rewritten freely?
8. How does recovery work, in one sentence?

## What this does not do

- Variable-length keys and values, overflow pages, and sub-databases; keys and values are `u64`.
- Concurrent writers (there is exactly one, as in LMDB) and real files or `mmap`.
- Merge and rebalance on delete, and the freelist as a B-tree (here it is a chain rewritten on each commit, which costs `free pages / 15`
  page writes per commit when the list is long; LMDB stores it in a tree to avoid that).
- Checksums on tree pages; only the meta page is checksummed, so silent corruption of other pages goes unnoticed.
