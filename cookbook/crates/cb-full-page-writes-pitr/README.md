# cb-full-page-writes-pitr

A database that crashes in the middle of writing a page can leave half of the old page and half of the new one on the disk. The log
cannot fix that by itself, because most log records say "add 5 to slot 3 of page 9", and adding 5 to a page that is half one version and
half another gives nonsense. This crate builds the two answers real systems use (Postgres' **full-page writes** and InnoDB's
**doublewrite buffer**), the redo that sits on top of them, and then the thing the same machinery makes possible: **point-in-time recovery**
from a backup that was copied while the database was running.

It is a small engine, not a database: eight-sector pages, a buffer pool, a log, checkpoints, and a crash injector that tears the page
write you name at the sectors you name. Every claim below is a test that does that, thousands of times.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-full-page-writes-pitr    # four demonstrations, ending in "all assertions passed"
cargo test --release -p cb-full-page-writes-pitr   # 16 tests, including random tears checked against an oracle
```

## Reading order

| File | What it holds |
|---|---|
| `src/page.rs` | `Page`: eight sectors, the LSN and checksum together in sector 0, `torn(old, new, mask)`. |
| `src/wal.rs` | `Rec`: delta, image, checkpoint, commit, restore point. `Wal` with a flushed prefix. |
| `src/engine.rs` | `Db`: buffer pool, WAL-before-data, `checkpoint`, `background_write`, `arm_crash`, three `Protect` modes. |
| `src/recover.rs` | `replay` (the redo loop) and `recover` (crash recovery). |
| `src/pitr.rs` | `Archive`, `backup_start` / `copy_page` / `backup_stop`, `Target`, `restore`, timelines. |
| `tests/protection.rs` | Torn pages and crash recovery, 9 tests. |
| `tests/pitr.rs` | Backups, targets, archive lag, gaps, timelines, 7 tests. |

## Part 1: how a page tears

A disk guarantees only that a small unit, a **sector**, is written whole or not at all. Real sectors are 512 bytes or 4 KiB, and a
database page is 8 KiB (Postgres) or 16 KiB (InnoDB), so a page write is several sector writes and a crash between them leaves a
**torn page**. Here a page is eight 8-byte sectors:

```text
sector 0:  [ checksum of sectors 1..7 : 32 bits | page LSN : 32 bits ]     one atomic sector
sectors 1..7:  seven data slots
```

Keeping the checksum and the LSN in sector 0 means they are written together, and the checksum covers everything else. A write that
reached only some sectors leaves a page whose checksum does not match. The test `a_checksum_detects_every_possible_tear` takes 200
random old and new pages and checks that all 254 mixed combinations of their sectors fail the check (the all-old and all-new
combinations are, correctly, valid pages). A 32-bit checksum could pass a tear by chance once in four billion; the test would not see
that, and a real system's page checksum has the same limit.

**The page LSN** is the LSN of the last log record applied to the page. Redo uses it to skip records the page already has, which
matters because `Add` is not idempotent.

## Part 2: why a delta log cannot repair a torn page

Run the tear on one page: ten transactions, a checkpoint, a change to page 0, then the checkpoint's flush of page 0 is cut off after
sectors 0, 1, 2 and 4 (mask `0b0001_0111`). Section 1 of the demo:

| Mode | Page 0 on disk passes its checksum | Recovery |
|---|---|---|
| `None` | false | refused: `TornPage { page: 0, lsn: 32 }` |
| `FullPageWrites` | false | ok, 0 damaged pages |
| `Doublewrite` | false | ok, 0 damaged pages |

With no protection, redo reaches the delta at LSN 32 ("add 100 to slot 2 of page 0"), finds a page that fails its checksum, and stops.
Without the checksum test it would apply the delta to the torn page and report success on a database that is still damaged. That is the more
dangerous case: the mutation table below includes "redo skips the checksum", which makes this scenario return `Ok` instead of the error.

## Part 3: full-page writes

Postgres' rule: **the first change to a page after a checkpoint logs the whole page**, not a delta. The engine decides with one
comparison:

```rust
let first_since_checkpoint = (p.lsn() as u64) < self.redo;   // not changed since the last checkpoint began
let rec = if self.mode == Protect::FullPageWrites && first_since_checkpoint {
    Rec::Image { lsn, xid, page, data: p }      // the page as it is after this change
} else {
    Rec::Delta { lsn, xid, page, slot, op }     // 32 bytes
};
```

Why it is enough. A page can only be torn if it was being written, so it was dirty, so it was changed after the last *completed*
checkpoint's redo pointer, so the log after that pointer contains an image of it. Redo restores the image unconditionally (whatever
the disk holds), and applies later deltas on top. The torn page is overwritten before anything reads it.

Redo restores an image **unconditionally**, and that matters. The mutation "apply an image only if the page's LSN is older" fails the
torn-page tests: a torn page can have its new header sector (a high LSN) with old data, so the LSN test says "already up to date"
and skips the repair.

**The checkpoint order matters as much.** `checkpoint` records the redo pointer, flushes every dirty page, writes the checkpoint record,
and only then updates the control record (`pg_control` in Postgres: a small file written atomically). A crash during the flush leaves the
control record pointing at the previous checkpoint, whose redo pointer is early enough to include the image of every page that is
dirty now. Moving the control update before the flush breaks this, and the chaos test finds it.

### The cost

Same workload (4,000 one-to-three-page transactions over 200 pages), only the protection changes:

| Mode | checkpoint every | WAL | full images | page writes | doublewrite writes |
|---|---|---|---|---|---|
| none | 500 txns | 375 KB | 0 | 2,045 | 0 |
| full-page writes | 500 txns | 13,034 KB | 1,584 | 2,045 | 0 |
| full-page writes | 2,000 txns | 3,571 KB | 400 | 946 | 0 |
| doublewrite | 500 txns | 375 KB | 0 | 2,045 | 2,045 |

(Sizes use Postgres' 8 KiB for a page image and 32 bytes for a delta, though the simulated page is 64 bytes. The ratio between a
page and a delta is what produces the 35 times; a workload that changed many tuples per page per checkpoint would show less.)

The cost is a **spike after every checkpoint that fades**. Images per 100 transactions, the ten windows after one checkpoint, 200 pages:

```text
  119   51   12   15    2    0    1    0    0    0
```

After a checkpoint every page is "untouched" again, so the first changes are expensive. By the time most pages have been
changed once, the changes are cheap deltas. Two consequences: spreading checkpoints further apart cuts log volume (the 2,000-transaction
row has a quarter of the images), and it is why Postgres tells you to tune `checkpoint_timeout` and `max_wal_size` up before turning
`full_page_writes` off.

> **Aside: why Postgres does not turn it off.** `full_page_writes = off` is safe only if the storage never tears an 8 KiB write, for
> example a filesystem or device that writes atomically at that size. Some deployments rely on this (ZFS with a matching record size
> is the usual example). The setting trades log volume for a belief about the hardware, and a wrong belief is paid for in a restore.

## Part 4: the doublewrite buffer

InnoDB takes the opposite trade. Before writing a batch of pages to their places, it writes them to a separate area, sequentially, and
waits. If a page then tears at its place, recovery finds a good copy in the area and copies it back; if the copy in the area is the torn
one, the page at its place is still the old good page and redo brings it up to date.

```rust
if self.mode == Protect::Doublewrite {
    self.disk.dw.push((p, page));      // 1: a whole, sequential write that is assumed to survive
    ...
}
self.disk.pages[p] = page;              // 2: the write that can tear
self.disk.dw.retain(|(q, _)| *q != p);  // 3: after it succeeds, the copy is not needed
```

The table above shows its cost: **the log is as small as with no protection (375 KB), and every page is written twice** (2,045 plus 2,045). So the
two systems pay in different currencies: Postgres pays in log volume (and so in replication bandwidth and archive size), InnoDB in
write amplification on the data files. A model assumption to know: here the doublewrite area is written atomically. In a real
system a crash can tear that write too, which is why InnoDB checksums the copies and why a copy is only used if its checksum is good (the code
does check `copy.ok()`).

## Part 5: crash recovery

`recover` does three things: with doublewrite, replace each damaged page with its good copy; **replay** the log from the control
record's redo pointer; take a checkpoint, so the next crash does not repeat the work.

```rust
Rec::Delta { lsn, page, slot, op, .. } => {
    if !p.ok()            { return Err(TornPage { page, lsn }); }   // there was no image: nothing to repair it from
    if p.lsn() < lsn      { p.apply(slot, op); p.seal(lsn); }       // apply once, never twice
}
```

Redo applies every record in the durable log, including those of transactions that never committed. Physiological redo does not
look at transactions at all: undo, or MVCC visibility, deals with uncommitted work (see `cb-heap-vacuum-toast-hot` for the Postgres
side). The oracle in the tests therefore replays every change whose record reached the durable log.

**The test.** `chaos` runs a random workload (transactions, open transactions that never commit, checkpoints, background writes) and
arms a crash that tears a random page write at a random sector mask. It then crashes, recovers, compares every page with an oracle that
replays the test's own list of changes up to the last durable record, and carries on from the recovered state for five more
rounds. 150 seeds, over 400 recoveries per mode, for full-page writes and doublewrite: no difference from the oracle and no damaged page.
For no protection: it must show failures, and it does (recovery refused, or a torn page left behind that no record touched).

**Recovery can be interrupted.** `recovery_can_itself_be_interrupted` recovers, crashes the recovered database immediately, recovers
again, and checks the state is identical. Redo is idempotent because of the page LSN, which is why a database can crash during
recovery and be restarted any number of times.

**WAL-before-data.** `flush_page` flushes the log up to the page's LSN before writing the page. Remove it and a page on the disk can
hold a change that the log has lost, so recovery produces a state no log prefix explains: the chaos test fails on its open
transactions, whose records are not flushed until a page write forces them out.

## Part 6: base backups and point-in-time recovery

A **base backup** is a copy of the data files. A database that cannot be stopped is copied while it runs, so the copy is **fuzzy**: page 1
is copied now, page 2 a minute later, and by then page 1's contents have changed. No single moment is in the copy. What makes it usable
is the log. The backup records a **redo pointer** (an immediate checkpoint, `backup_start`) and an **end LSN** (`backup_stop`), and
restoring means replaying the log from the first to at least the second. Replay corrects every page to the same later moment, whatever
age the copy of each one was.

In the demo, 16 pages were copied one at a time, with writes in between. The copy took 181 log records, 4 of the 16 pages were copied in the middle of a write, and
the backup is consistent only after replay to LSN 271. The first test (`a_fuzzy_backup_restores_to_the_latest_state`) asserts that the
backup contains torn pages, restores it, and compares with the oracle.

**This is why `pg_basebackup` needs full-page writes.** The copy of a page that was being written is a torn page. With full-page
writes the log has its image (it was changed after the backup's checkpoint), so redo repairs the copy. Without them, `restore` returns
`TornPage`: `a_fuzzy_backup_without_full_page_writes_is_not_restorable`. The same mechanism that survives a crash protects the backup.

### The archive

`archive_command` copies the log to safe storage in whole segments, 16 records here (16 MiB in Postgres). Only a *complete* segment is
copied until a segment switch is forced. In the demo the log ends at LSN 110 and the archive at 96, so a disaster now loses 14
records, 14 committed changes in the worst case. That window is the real recovery-point objective of archive-based backup, and why systems add
streaming replication or `archive_timeout`. The test `the_archive_lags_the_log_by_whole_segments` restores from a non-forced archive and
checks the result equals the oracle at LSN 96.

### Recovery targets

`restore(backup, archive, timeline, target)` replays the archived log along the timeline's path until the target:

| Target | Stops | Postgres setting |
|---|---|---|
| `Latest` | at the end of the archive | (the default) |
| `Lsn(x)` | after record *x* | `recovery_target_lsn` |
| `Time(t)` | after the last commit with time ≤ t | `recovery_target_time` |
| `Name(n)` | at the restore point record | `recovery_target_name` with `pg_create_restore_point` |
| `Xid { xid, inclusive }` | after the commit of *xid*, or just before its first change | `recovery_target_xid` with `recovery_target_inclusive` |

The demo restores a history in which one transaction (the "mistake") wipes two slots:

| Target | Stop LSN | State equals the oracle |
|---|---|---|
| latest | 334 | yes |
| named point `before_import` | 300 | yes |
| just before the bad transaction | 314 | yes |
| the bad transaction, inclusive | 317 | yes |

"Just before the bad transaction" is the use case: the restored state differs from the live database, which still has the mistake.
Two refusals are tested: a target the archive does not reach (`TargetNotReached`), and a target earlier than the backup's end LSN
(`NotConsistent`, because the pages would be at mixed ages). A gap in the archive (a lost segment) is also `TargetNotReached`,
because the replay would skip records.

> **Aside: the exclusive transaction target here is not Postgres'.** Postgres stops just before the commit record, and the transaction's
> changes are in the pages but invisible, because its commit status is never recorded. This engine has no MVCC and no commit
> log, so a stop "before the commit" would leave the changes visible. It therefore stops before the transaction's first change, which is
> correct only because the test transactions run one at a time. With interleaved transactions you need visibility, as in the vacuum recipe.

### Timelines

After a restore you promote the database and it starts writing. Its new log would reuse the LSNs of the future you abandoned: log
positions 112 and up were already written once, on the old history. Mixing them in one archive would corrupt both. A **timeline** is the fix:
promotion starts timeline 2 with a *history entry* (parent 1, fork at LSN 111), and from then on the archive keeps timeline 2's records under
timeline 2's number. A restore of timeline 2 reads timeline 1's records up to the fork, then timeline 2's own:

```rust
pub fn path(&self, tli: u32, upto: u64) -> Vec<Rec> {
    let mut out = match t.parent { Some((p, fork)) => self.path(p, fork.min(upto)), None => vec![] };
    out.extend(t.recs.iter().filter(|r| r.lsn() <= upto).cloned());
    out
}
```

In the demo: restore to the point at LSN 111 gives timeline 2, forked from `(1, 111)`. Four more transactions run on it. Timeline 1 ends at LSN 128, timeline 2 at
125, the two states differ, and restoring timeline 1 again still gives the original future, bit for bit. The test checks that the path
along timeline 2 has every LSN from 1 to its end exactly once. Without the `fork.min(upto)` limit a restore of timeline 2
would pull in the abandoned records after the fork, and the test fails.

## Asides

> **Aside: this is the same idea as the disaggregated log.** In Aurora's design (`cb-disaggregated-log-storage`) the storage nodes
> receive only redo records and build pages themselves, so there are no page writes to tear and no full-page images. This recipe is the design
> that Aurora departs from, and the reason it can: the torn-page problem exists because the *database* writes pages.

> **Aside: why checkpoints are a trade.** More frequent checkpoints shorten crash recovery (less log to replay) and raise log volume under full-page writes. The 500 versus
> 2,000 rows show 3.6 times the WAL for a four-times-shorter recovery window. There is no free setting, and `checkpoint_timeout` is
> where Postgres exposes the choice.

> **Aside: backups are only as good as their last restore.** The tests here restore every backup they take and compare the result
> with an independent oracle. A backup that has never been restored is a hope. The restore test is cheap in this crate and expensive in
> a real system, which is why real systems script it.

## Real systems, mapped

| This crate | PostgreSQL | MySQL InnoDB |
|---|---|---|
| `Protect::FullPageWrites` | `full_page_writes`, full-page images (FPI) in WAL | |
| `Protect::Doublewrite` | | the doublewrite buffer (`innodb_doublewrite`) |
| page LSN, `replay` | `pd_lsn`, `XLogReadBufferForRedo` | page LSN in the FIL header, redo apply |
| `Control` | `pg_control` | the checkpoint fields in the redo log header |
| `checkpoint` | checkpointer, `CHECKPOINT_*`, redo pointer | fuzzy checkpoint of the redo log |
| `backup_start` / `backup_stop` | `pg_backup_start` / `pg_backup_stop`, `pg_basebackup` | MySQL Enterprise Backup, Percona XtraBackup (copy files, then apply the redo it captured) |
| `Archive::archive` | `archive_command`, `archive_timeout` | binary log archiving |
| `Target` | `recovery_target_time`, `_lsn`, `_xid`, `_name` | `mysqlbinlog --stop-datetime`, `--stop-position` |
| timelines | `timeline history` files, `recovery_target_timeline` | (none: binary log positions and GTIDs instead) |

The InnoDB column reflects what I know of its documented behaviour. I could not read either engine's source from the build container, so
the names are for orientation and not quotations. In particular, XtraBackup and the binary-log approach are different enough from
Postgres' (a logical log of row changes, as opposed to a physical one of page changes) that the right-hand cells are only "the equivalent job".

## Break it yourself

Make each change, run `cargo test --release -p cb-full-page-writes-pitr`, and see what fails. I made each and saw the failures listed.

| Change | Where | What fails |
|---|---|---|
| Never log a full image (`first_since_checkpoint = false`) | `Db::write` | The torn-page repair, the full-page-writes chaos test, the volume test, and every fuzzy-backup restore. |
| Redo skips the checksum test | `replay` | The no-protection tests (recovery succeeds on a damaged page) and the no-full-page-writes backup test. |
| Redo ignores the page LSN and always applies a delta | `replay` | The doublewrite tests (a delta is applied twice) and the no-protection chaos. |
| An image is applied only if the page LSN is older | `replay` | The torn-page repair, the full-page-writes chaos test, and every restore with a torn backup page. |
| The doublewrite copy is never used | `recover` | The two doublewrite tests. |
| The log is not flushed before the page is written | `Db::flush_page` | All three chaos tests. |
| The control record is updated before the pages are flushed | `Db::checkpoint` | All three chaos tests (a crash during the flush leaves a control record that points too late). |
| Skip the "not before the backup's end" check | `restore` | `a_restore_may_not_stop_before_the_backup_ended` and the targets test. |
| The timeline path ignores the fork LSN | `Archive::path` | The timelines test. |
| The time target uses `<` instead of `<=` | `stop_lsn` | The targets test. |

## Questions you should now be able to answer

1. Why can a redo record "add 5 to slot 3" not be applied to a torn page, and why does an image not have the problem?
2. Why does the first change to a page after a checkpoint log the whole page, and why not the second?
3. A page is torn while the checkpointer writes it. Which checkpoint's redo pointer does recovery start from, and why does it contain an image of that page?
4. Why does redo restore an image whatever the page's LSN, but apply a delta only if the page's LSN is lower?
5. Why is the log volume of full-page writes shaped like a spike after each checkpoint?
6. What does the doublewrite buffer cost, and in what currency compared with full-page writes?
7. Why must the control record be written after the checkpoint's pages are flushed?
8. Why is a fuzzy base backup consistent only after replay, and to which LSN?
9. Why does `pg_basebackup` need full-page writes?
10. What is the recovery-point objective of an archive that copies whole segments?
11. Why can you not restore to a time that falls inside the backup window?
12. Why does promotion start a new timeline, and what would go wrong if it reused the old one?

## What this does not do

- **Concurrency.** One thread, no overlapping transactions, no checkpoint running beside writers. A real checkpointer spreads its writes
  out in time, and a page can be dirtied again while it is being flushed.
- **Undo and MVCC.** Redo applies uncommitted changes and nothing removes them. The transaction targets are correct only for transactions that
  run one at a time (see the aside above).
- **Real page structure.** A page is seven integers. There are no tuples, no free space map, no hint bits (which make Postgres
  set bits on a page without logging, a known interaction with checksums).
- **Atomic doublewrite and control record.** The doublewrite area and the control record are assumed to be written whole. Real systems
  checksum them and keep two copies.
- **Eviction.** The buffer pool holds every page, so the background writer is the only way a dirty page reaches the disk before a checkpoint.
- **WAL archive details.** No compression, no parallel restore, no retention or pruning, no `restore_command` fetching on demand, no
  streaming. Segments are 16 records.
- **Logical backups.** `pg_dump`-style logical backups, snapshots by the storage layer, and incremental or block-level backups (pgBackRest, WAL-G delta
  backups) are not built.
