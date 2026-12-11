# cb-heap-vacuum-toast-hot

In PostgreSQL an `UPDATE` does not change a row. It writes a new version and leaves the old one for any reader that still needs it.
That single design choice produces three things every Postgres engineer must understand: **bloat** (the old versions pile up),
**VACUUM** (the process that removes them), and the tricks that keep the cost down: **HOT updates**, **page pruning** and **TOAST**
for big values. This crate rebuilds them on a small heap and checks them against a model, including the case that
bites in production: a long-running query that stops cleanup.

It sits beside `cb-mvcc-version-storage-gc` (version chains in general). This recipe is the Postgres-specific layout.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-heap-vacuum-toast-hot     # five experiments with the numbers below
cargo test --release -p cb-heap-vacuum-toast-hot
```

## Reading order

| File | What it holds |
|---|---|
| `src/mvcc.rs` | The commit log (`Clog`) and `Snapshot`. A transaction id the log forgot reads as aborted. |
| `src/toast.rs` | Compression (run-length, standing in for pglz and lz4), 64-byte chunks in a side table, pointer in the row. |
| `src/heap.rs` | Slotted pages, tuple versions, two indexes, visibility, HOT update, `prune_page`, `vacuum`, `check`. |
| `tests/oracle.rs` | 30 seeds of random transactions, aborts, vacuums and a held snapshot, against a model. |
| `tests/behaviour.rs` | One test per mechanism below. |

Pages here are logical structures with byte accounting (1,024-byte pages, 24-byte header and tuple headers, 4-byte line pointers), not raw bytes.
Page byte layouts are covered by `cb-disk-btree-on-buffer-pool`.

## The tuple and its visibility

Each version carries `xmin` (the transaction that created it) and `xmax` (the one that deleted or replaced it, 0 if none). A snapshot
records which transactions had committed when it was taken. A version is visible to a snapshot when:

```text
created   =  xmin is committed and before the snapshot (or is my own transaction)
deleted   =  xmax is committed and before the snapshot (or is my own)
visible   =  created and not deleted
```

An `UPDATE` sets `xmax` on the old version and writes a new one. Both exist until the old one is dead to everyone.

### Worked example: a row through three updates

```text
 t=1  insert  row 7 counter=0        slot 1: [xmin=10 xmax=0   counter=0]
 t=2  update  counter=1 (txn 11)     slot 1: [xmin=10 xmax=11  counter=0]  -> slot 2
                                     slot 2: [xmin=11 xmax=0   counter=1]
 t=3  update  counter=2 (txn 12)     slot 2: [xmin=11 xmax=12  counter=1]  -> slot 3
                                     slot 3: [xmin=12 xmax=0   counter=2]
```

A snapshot taken between t=1 and t=2 sees slot 1; one after t=3 sees slot 3. When every snapshot is newer than transaction 12,
slots 1 and 2 are dead. They still occupy a page. Nothing has freed them yet, and that is bloat.

## HOT: heap-only tuples

The index on `id` points at slot 1. A plain update would add a new index entry for slot 2, then slot 3, so a row updated 3,000
times would have 3,000 index entries in every index of the table, each pointing at a mostly dead tuple.

A **HOT update** avoids that when two things hold: the update changes no indexed column, and the new version fits on the same page.
The new version is marked `heap_only`: no index entry points at it. It is reached from slot 1 by following the chain
(`hot_updated` on the old version, `next` pointing to the new one on the same page).

```text
 index entry (id=7) ──► slot 1 [dead, hot_updated] ─► slot 2 [dead, hot_updated] ─► slot 3 [live, heap_only]
```

Lookup follows `chain_visible`: start at the slot the index names, test each version for visibility, hop along the chain.

### Pruning: cleaning a page without touching an index

When a page is full and an update needs room, `prune_page` runs first. For each chain, versions that are dead to everyone at the
current horizon are removed from the front, and the root slot becomes a **redirect** to the first surviving version:

```text
 before  slot 1 [dead]   slot 2 [dead]   slot 3 [live]            index -> slot 1
 after   slot 1 [redirect -> 3]  slot 2 [unused]  slot 3 [live]   index -> slot 1  (unchanged)
```

A redirect costs 4 bytes instead of a whole tuple, and the index still works. If the whole chain is dead (the row was deleted), the
root becomes a 4-byte `Dead` stub; slot reuse has to wait for VACUUM, because an index entry may still name that slot.

The numbers, from `main.rs`: 3,000 updates of 10 rows that touch only the counter produce 2,997 HOT updates and 3 ordinary ones.
The table stays at **2 pages**, with 376 prunes along the way, and the indexes grow from 20 entries to only 26. VACUUM never ran.

The same 1,000 updates (100 rounds of 10 rows) that also change an indexed column can never be HOT:

```text
after 1000 updates, no VACUUM    pages 60  tuples 1010  index entries 2020
after VACUUM                     pages 60  tuples   10  index entries   20
```

Pruning alone does not help here, because each version is on its own root with its own index entries. VACUUM removes the dead
tuples and 2,000 index entries. The table is still 60 pages: plain VACUUM makes space reusable but does not give pages back to the
operating system (only trailing empty pages are truncated; `VACUUM FULL` rewrites the table).

## VACUUM, in order

`Heap::vacuum` performs the phases in the order Postgres does:

1. **Prune every page**, as above.
2. **Collect the Dead stubs**, the slots that indexes may still name.
3. **Remove those index entries** from every index.
4. **Free the stubs** (`Unused`), now safe to reuse.
5. **Freeze** old tuples.
6. **Delete orphaned toast chunks.**

Step 4 must come after step 3. Freeing a slot while an index entry still names it lets the next insert reuse the slot, and the old entry then points at an unrelated
row. `Heap::check` verifies that no index entry points at an unused slot; the mutation in the break-it table shows it firing.

### Worked example: the long-running query

One session opens a snapshot and stays idle, perhaps a forgotten report or a transaction left open in a pool. Meanwhile the table is updated 80 rounds:

```text
VACUUM with the reader still open   pages 48  tuples 810  index entries 960
   the reader still sees counter 0 on row 3; the writer sees 80
VACUUM after the reader left        pages 48  tuples  10  index entries  20
```

`oldest_xmin` is the minimum over the snapshots in use. A version deleted after that is still visible to someone, so VACUUM must
keep it. 810 tuples stay for 10 rows. This is the standard cause of "autovacuum runs but the table keeps growing": look for the oldest
transaction in `pg_stat_activity`. When the reader leaves, the next VACUUM frees everything at once.

## Freezing and wraparound

A tuple is visible only if the commit log says `xmin` committed. The log is finite: Postgres keeps transaction ids in 32 bits and
must eventually forget old ones. A tuple whose creator is forgotten would read as aborted and vanish. So VACUUM **freezes** old
tuples (sets a flag that means "visible to everyone, no need to ask"), after which the log can be truncated.

`main.rs` truncates the log after 300 transactions:

```text
without VACUUM: 0 of 20 rows still visible after the log was truncated
with    VACUUM: 20 of 20 rows still visible after the log was truncated
```

That is transaction-id wraparound in miniature, and why an autovacuum that cannot run for long enough forces a database to stop accepting writes.

## TOAST: large values

A page holds a handful of tuples, so a 3,000-byte value cannot sit in a row. `ToastTable::store` follows Postgres's order:

1. at most 200 bytes: store inline;
2. otherwise try compression; keep it if it saves a quarter or more; if it now fits inline, done;
3. otherwise cut the (compressed) value into 64-byte chunks in a side table and keep a 17-byte pointer in the row.

From `main.rs`: 3,000 repeated bytes compress to a few pairs and stay inline. 3,000 noisy bytes cannot be compressed and become **47
chunks**. Reading a toasted value fetches its chunks in order and joins them; a query that never selects that column never touches them.

Two consequences follow, both tested:

- An update that does not mention the big column copies the *pointer*, not the value: chunks stay at 47. This is why updating a
  counter on a row with a large document is cheap in Postgres.
- An update that rewrites the value creates a second set of chunks, while the old version still needs the first. VACUUM deletes the
  chunks that no live version points to, so toast bloat is cleaned by the same machinery.

## Asides

**Why a lookup through the secondary index rechecks the column.** Index entries are added when a root tuple is made and removed only
by VACUUM. An entry for tag 2 may point at a row whose current version has tag 3. `by_tag` follows the chain and checks the
version's own tag. The index narrows candidates; the heap decides.

**Why `Dead` stubs and `Redirect`s exist at all.** Both are a 4-byte pointer standing in for a whole tuple, so that an index entry keeps
meaning something without the index being touched during pruning. Pruning is cheap enough to do while serving a query. Cleaning
indexes is not, so it is left to VACUUM.

**Why an aborted transaction needs no undo.** Its versions have an `xmin` that aborted, so no snapshot ever sees them, and pruning
frees them as dead. Postgres has no undo log for this reason; the price is the cleanup work above.

**`fillfactor`.** Postgres lets a table leave pages partly empty so that HOT updates find room. Here the three ordinary updates in the HOT workload
are cases where the page was full even after pruning.

## Real systems, mapped

| Idea here | In PostgreSQL |
|---|---|
| `xmin`, `xmax`, `next`, `heap_only`, `hot_updated` | The heap tuple header (`t_xmin`, `t_xmax`, `t_ctid`, and the HEAP_ONLY_TUPLE and HEAP_HOT_UPDATED flags). |
| `prune_page` with redirects and dead stubs | Page pruning (`heap_page_prune`), with LP_REDIRECT, LP_DEAD and LP_UNUSED line pointers. |
| `vacuum` phases | Lazy VACUUM: heap scan, index vacuum, heap vacuum; with a visibility map and free-space map that this crate omits. |
| `oldest_xmin` | The "xmin horizon", held back by old snapshots, replication slots and prepared transactions. |
| `FREEZE_AGE`, `Clog::truncate` | `vacuum_freeze_min_age`, `autovacuum_freeze_max_age`, truncation of the commit log (`pg_xact`). |
| TOAST threshold, chunks, pointer | TOAST: a threshold near 2 kB, chunks of about 2 kB, pglz or lz4 compression, a `pg_toast` table per table. |

The right column is from memory; thresholds and names are as I recall them and were not checked against the source here.

## Break it yourself

Make each change, run `cargo test --release -p cb-heap-vacuum-toast-hot`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Skip removing index entries: replace the `id_index.retain(...)` line with `let _ = &dead;` | `Heap::vacuum` | Three behaviour tests fail: `check` finds index entries naming freed slots. |
| Ignore held snapshots: `held.min(...)` becomes `self.snapshot(0).xmin` | `Heap::oldest_xmin` | `a_long_running_snapshot_stops_vacuum...` fails: the reader loses its rows. |
| Never freeze: replace `t.xmin + FREEZE_AGE < horizon` with `false` | `Heap::vacuum` | `without_freezing_forgetting_old_transaction_ids...` fails: all 20 rows vanish. |

## Questions you should now be able to answer

1. Why does a Postgres `UPDATE` leave a table larger even when the row count is flat?
2. What makes an update HOT? What do you gain, and what happens when the page is full?
3. What is a redirect line pointer, and why is a 4-byte stub kept instead of freeing the slot?
4. Why must VACUUM remove index entries before it frees the heap slots?
5. A table keeps growing though autovacuum runs. Where do you look first, and why?
6. What does freezing protect against?
7. Why does updating one small column of a wide row not copy the wide value?
8. Why can a secondary index entry be stale, and what does a lookup do about it?
9. Why does plain VACUUM not shrink the file?

## What this does not do

- A visibility map and a free-space map: VACUUM scans every page and inserts look for room by scanning.
- Real byte layouts, `fillfactor`, `VACUUM FULL`, `CLUSTER`, or truncating trailing empty pages.
- Index-only scans, multi-column or unique indexes (uniqueness is checked by a visible-version lookup on `id`).
- Isolation beyond READ COMMITTED with a snapshot per statement, and no row locks or `SELECT FOR UPDATE`.
- Subtransactions, two-phase commit, or the multixact machinery for shared locks.
