# cb-disaggregated-log-storage

A traditional database writes a page to disk and a redo log to protect it. Aurora and Neon noticed that the log alone is enough: if the
storage service can turn a log into pages, the database never has to send a page anywhere. The compute node ships redo records, a
fleet of storage segments stores them, and a page is built on demand. This crate builds that storage protocol: six segments in three
zones, durability by a 4-of-6 write quorum, a read point (the VDL) that never lands in the middle of a mini-transaction, recovery that
reads three segments and replays nothing, and an epoch that locks out a primary that has been replaced.

It is the storage-side counterpart of `cb-raft-membership-snapshots-multiraft` (4104): Raft keeps replicas identical by electing one
leader; here the primary is the only writer, so a quorum plus an epoch is all the coordination needed.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-disaggregated-log-storage    # the four demonstrations below, ending in "all assertions passed"
cargo test --release -p cb-disaggregated-log-storage   # 13 tests, including 40 chaos seeds checked against an oracle
```

## Reading order

| File | What it holds |
|---|---|
| `src/segment.rs` | `Segment`: `put` (idempotent, epoch-checked), `truncate`, `read_page` (image plus replay), `coalesce`, `gc`. `Op::Add` is deliberately not idempotent. |
| `src/volume.rs` | `Volume` (six segments, zones, failures, message loss, gossip) and `Primary` (`write`, `tick`, `commit`, `read`, `recover`). |
| `tests/protocol.rs` | Quorum arithmetic, zone failures, convergence under loss, mini-transactions, fencing, stray records, GC, recovery trace, chaos. |
| `src/main.rs` | The demonstrations whose output is quoted below. |

## Part 1: the model

A **record** is the change to one page: `Set slot=value` or `Add slot+=delta`, with its **LSN** (log sequence number, a global counter
the primary hands out) and a flag `cpl`. A **page** here is eight `u64`s, which is enough to show everything without a buffer pool.
A page's value at LSN *L* is the result of applying, in LSN order, every record for that page with LSN ≤ *L*.

A **segment** stores records and nothing else is authoritative. It does not know which records are durable. It knows only its **SCL**
(Segment Complete LSN): the largest *n* such that it holds every record 1 to *n*. A record can arrive late, early, or twice:

```rust
pub fn put(&mut self, r: Record, epoch: u64) -> Result<Lsn, SegError> {
    if epoch < self.epoch { return Err(SegError::Fenced); }
    self.epoch = epoch;
    if r.lsn > self.floor {
        self.records.insert(r.lsn, r);          // a second copy overwrites itself
        self.index.insert((r.page, r.lsn));
    }
    self.advance_scl();                          // walk forward over the gap-free prefix
    Ok(self.scl)
}
```

> **Aside: why `Add` and not only `Set`.** `Set` is idempotent: applying it twice leaves the same page. Real redo records are not
> (they say "insert this tuple at slot 7"). With only `Set`, a bug that applies a record twice would go unnoticed. `Add` turns every
> duplicated or reordered application into a wrong total, so the oracle comparison in the tests catches it.

The **volume** is six segments in zones `[0,0,1,1,2,2]`. The **primary** sends every record to all six and counts acknowledgements.

| Term | Meaning | Who computes it |
|---|---|---|
| durable | the record has 4 acknowledgements | the primary |
| **VCL** | highest LSN such that every record up to it is durable | the primary |
| **CPL** | a record that ends a mini-transaction (both halves of a page split, say) | the writer sets it |
| **VDL** | highest CPL at or below the VCL | the primary |

Commit means "wait until VDL ≥ my LSN". Reads are only allowed at read points ≤ VDL.

## Part 2: why 4 of 6

Two numbers fix the design, and the first test checks them by enumerating every subset of six:

* **Write quorum 4, read quorum 3, 4 + 3 > 6.** Any set of three segments you can read contains at least one copy of every durable
  record. Recovery relies on this: it cannot see which records were acknowledged, only that each one is on at least four segments.
* **Write quorum 4, 4 + 4 > 6.** Two primaries cannot both reach a write quorum on disjoint sets. Combined with the epoch (Part 6), this
  is what stops a split brain.

The test also shows that a write quorum of 3 breaks the second property: two disjoint groups of three exist.

Why six and not three? Because the failure unit is a **zone**, which takes two segments with it, and the system must survive a zone
plus one more failure for reads. The demo prints the table:

| Failure | Writes (need 4) | Reads and recovery (need 3) |
|---|---|---|
| none | yes | yes |
| one segment | yes | yes |
| one zone (2 segments) | yes | yes |
| one zone plus one more segment | **no** | yes |
| two zones | no | no |

With three copies in three zones, a zone failure plus one slow disk leaves one copy, and a 2-of-3 write quorum is gone. Six copies
and 4-of-6 keep writing through a whole zone going away, and keep the data readable through a zone plus one more segment, which
is also what lets the system repair itself: it can still read three copies to build the replacement.

> **Aside: why a quorum and not "all six".** Waiting for every segment makes the slowest disk, or any single failure, the commit
> latency. A quorum lets the two slowest answers be ignored. The cost is the machinery of Parts 4 and 5: segments are not identical,
> and something must reconcile them.

## Part 3: the write path

```rust
pub fn write(&mut self, v: &mut Volume, page: u32, op: Op, cpl: bool) -> Result<Lsn, WriteError> {
    if self.fenced { return Err(WriteError::Fenced); }
    if self.next_lsn - self.vdl > self.lal { return Err(WriteError::Backpressure); }
    let lsn = self.next_lsn;  self.next_lsn += 1;
    self.log.insert(lsn, Inflight { rec: Record { lsn, page, op, cpl }, acked: BTreeSet::new() });
    for s in 0..N { self.send(v, lsn, s); }     // all six, in parallel in the real system
    self.advance();
    ...
}

fn advance(&mut self) {
    while let Some(f) = self.log.get(&(self.vcl + 1)) {
        if f.acked.len() < WRITE_Q { break; }    // the next record is not durable yet: stop
        self.vcl += 1;
        if f.rec.cpl { self.vdl = self.vcl; }
        self.log.remove(&self.vcl);
    }
}
```

Three behaviours are worth following by hand.

**An acknowledgement lost on the way back.** `send` stores the record on the segment, then may lose the acknowledgement. The record
is on the segment but not counted. `tick` sends it again; `put` is idempotent, so the second copy does nothing and is acknowledged.

**Out of order.** Records 8 and 9 can become durable before 7. The VCL stays at 6 until 7 reaches four segments, then jumps to 9. A
record is never *visible* before everything before it is durable, which is what makes "replay in LSN order" safe.

**The LSN allocation limit (LAL).** `next_lsn - vdl > lal` refuses new writes. If storage falls behind, the primary would otherwise
allocate LSNs without bound and hold them all in memory. Refusing is backpressure: the cost of a slow storage fleet is slower
writes, not a growing queue.

> **Aside: why the VDL and not the VCL.** The VCL can lie in the middle of a mini-transaction. A B-tree page split touches two or three
> pages; if the volume were readable at the point where one half is durable and the other is not, a reader would see a tree that
> never existed. The writer marks the last record of the unit as a CPL, and readers and recovery use the VDL. The test
> `vdl_stops_at_a_consistency_point` writes the first half of a split, shows `(vcl, vdl) = (3, 2)`, and shows a read at 3 refused.

**What the demo shows.** 2000 updates to 50 pages are 12,000 records sent (2000 × 6 segments), 375 KB on the wire at 32 bytes a record.
The comparison line in the demo assumes a page-shipping design that sends the 50 dirty pages to six replicas at each of 40
checkpoints: 96,000 KB, 256 times more. The 32-byte record, the checkpoint count and the 8 KB page are assumptions of the model, not
measurements of a real system, so read the ratio as the shape of the argument and not as Aurora's number. The Aurora paper reports several times fewer I/Os per transaction than mirrored MySQL on its benchmark (the exact
figure is from memory: UNVERIFIED).

## Part 4: reading a page

A segment answers "page *p* as of LSN *L*" by finding the newest image of *p* at or below *L*, then applying *p*'s later records:

```rust
let (mut p, from) = match self.images.range((page, 0)..=(page, lsn)).next_back() {
    Some(((_, l), img)) => (*img, *l),
    None => ([0; 8], 0),
};
if from < lsn {
    for (_, l) in self.index.range((page, from + 1)..=(page, lsn)) { apply(&mut p, &self.records[l].op); }
}
```

The segment refuses two cases instead of guessing. `lsn > scl` is `NotReady`: it has a hole below *L* and a replay would silently skip a
record. `lsn < floor` is `TooOld`: the history was garbage collected.

**Worked example.** After the 2000 updates, page 3 is `[0, 10, 0, 10, 0, 10, 0, 10]`. The first read replays 40 records (2000
updates over 50 pages is 40 per page). The background **coalesce** writes an image of every page at the segment's SCL. The same read
afterward replays 0 records and returns the same page; the test asserts that both reads and every read at other LSNs are unchanged.
The point is where the work happens: in a traditional database the page is rebuilt by the writer's checkpointer, on the writer's
CPU, and written back over the network. Here it is done by storage, off the commit path, on its own CPU.

**Reads need no quorum.** The primary knows which segments are complete to a given point, so it sends a read to one segment. This
crate approximates that by asking live segments in turn. A read quorum is needed only when the primary has lost that knowledge,
which is recovery.

**Garbage collection and time travel.** `gc(floor)` writes an image of every page at *floor*, then drops every record at or below it.
A read at 250 still gives the oracle's answer; a read at 199 after `gc(200)` is refused. In the real systems the floor is the
oldest read point any replica or snapshot still uses. This is also the mechanism behind cheap branching in Neon: a branch is a read
point and a new write stream, and the history under it must not be collected. This crate has no branches (see the last section).

## Part 5: repair without the primary

Segments differ: one was down, one missed a message. **Gossip** repairs this without involving the primary. Each segment compares
what it has with its peers and copies what it is missing. After the lossy test (40% of messages and acknowledgements lost, 200
writes) gossip leaves all six segments with SCL 200, and every page at LSN 200 identical to the oracle's.

## Part 6: recovery and the epoch

When the primary crashes, a new one starts. Nothing is replayed and no page is read. It does four things:

1. **Fence.** Pick epoch = (highest epoch seen) + 1 and write it to every segment it can reach (at least three). A segment refuses
   `put` from an older epoch. The old primary now has at most three segments that still accept it, which is fewer than four, so it
   cannot make any record durable even if it is alive and was only partitioned away. It also finds out, as soon as one of its writes
   reaches a fenced segment: `write` returns `Fenced`.
2. **Find the end of the log.** Take the union of the records on the three or more reachable segments. The VCL is the gap-free
   chain from the highest garbage-collection floor. The VDL is the highest CPL at or below it.
3. **Truncate.** Delete every record above the VDL on every reachable segment, and note `(epoch, VDL)` for the segments that are down.
4. **Repair.** Give every reachable segment every record up to the VDL, and start allocating LSNs at VDL + 1.

**Worked example** (the test `the_readme_recovery_trace` builds exactly this). Seven records; consistency points at 1, 2, 4 and 7.

| Record | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|
| CPL | yes | yes | no | yes | no | no | yes |
| Held by | S0-S4 | S0-S4 | S0-S4 | S0-S3 | S0, S1, S2 | S0, S1 | S0 |
| Copies | 5 | 5 | 5 | 4 | 3 | 2 | 1 |

The primary dies. S0, S3 and S4 are unreachable, so recovery reads S1, S2 and S5.

* The union is records 1 to 6 (record 7 lives only on S0). The chain is gap-free to 6, so VCL = 6.
* The highest CPL at or below 6 is record 4, so **VDL = 4**. Records 5 and 6 have no CPL after them: they may be the front half of
  a mini-transaction. They are deleted.
* Record 4 was durable (four copies on S0 to S3), and the read set contains S1 and S2, which hold it. That is the 4 + 3 > 6 guarantee at work.
* S0 later returns holding records 5, 6 and 7. `restore_segment` first applies the recorded `(epoch 2, VDL 4)` truncation, so those
  records are gone before S0 serves a read. Without that step, the new primary would assign LSN 5 to a different record, and S0
  would hold a conflicting record 5.

> **Aside: recovery may keep an unacknowledged record.** If a record above the last acknowledged commit happens to be on a reachable
> segment and the chain is gap-free through a CPL, recovery keeps it. The client never got a commit for it, but the database state is
> still consistent. The guarantee is "no acknowledged commit is lost", not "nothing unacknowledged survives". The demo's section 4
> shows the other case, a stray record after a gap, which is discarded.

**Why this is fast.** A conventional database after a crash replays the log from the last checkpoint before it accepts a connection.
This one needs one round trip to three segments plus the repair copies. The pages are materialised later by the storage nodes,
in the background, as reads ask for them. The Aurora paper reports recovery on the order of ten seconds, independent of how much was in flight at
the crash (from memory: UNVERIFIED, and not something this crate measures).

## Asides

> **Aside: how this differs from Raft.** Raft chooses a leader by vote and the leader's log is the truth. Here the primary is chosen
> outside this system (the control plane starts a new compute node), so no election is needed. The epoch plays the part of Raft's
> term, and "write to a quorum, read from a quorum that must intersect" is the same quorum argument as in Raft's commit rule. What is
> avoided is the log-matching machinery: there is one writer at a time, and LSNs are dense, so a segment's records are a prefix plus
> holes, never a divergent branch. The truncation on recovery is what keeps it that way.

> **Aside: why records are never "undone".** The segment never deletes a record because a transaction rolled back. Rollback is itself
> a set of new records (compensating changes), as in ARIES. The only time a record is removed is when it was never durable, in
> truncation. This is why a page at any LSN is a pure function of the records at or below it.

> **Aside: the log applicator in a different place.** MySQL's InnoDB recovery applies the redo log when the server starts. Here the
> same applicator runs continuously inside the storage fleet. The code is the same idea; what changed is *when* and *where* it runs.

## Real systems, mapped

| This crate | Aurora | Neon | Notes |
|---|---|---|---|
| Six segments, three zones, 4-of-6 | Protection group of six, two per AZ | Three safekeepers in three AZs; pageservers are not the durability layer | Neon replaces 4-of-6 with a Paxos-like protocol among three safekeepers. |
| `Segment` | Storage node | Safekeeper (WAL) plus pageserver (pages) | Neon splits the roles; Aurora's storage node does both. |
| Record `{lsn, page, op}` | Redo record | WAL record | Postgres WAL for Neon and Aurora PostgreSQL. |
| CPL and VDL | CPL and VDL | Last record of a WAL record group, `commit_lsn` | The names are Aurora's. UNVERIFIED for Neon's exact field names. |
| `coalesce` | Background page materialisation | Pageserver image and delta layers | Neon organises records into layer files by key and LSN range. |
| `gc(floor)` | Backtrack window and snapshot horizon | `gc_horizon` and PITR window | |
| Epoch and fencing | Volume epoch | Safekeeper term | |
| `Primary::recover` | Crash recovery at the storage tier | Compute restart from the pageserver at `last_record_lsn` | |
| Gossip | Peer-to-peer segment repair | Safekeepers recover from each other's WAL | |

The Aurora column follows the SIGMOD 2017 paper. The Neon column is from the public architecture overview and is less certain; where a
specific name matters, check the source (`safekeeper/`, `pageserver/` in the neon repository). I could not read either from the
build container, so treat the table as a map of ideas and not a quotation.

## Break it yourself

Make each change, run `cargo test --release -p cb-disaggregated-log-storage`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Never refuse an old epoch: `if epoch < self.epoch` to `if false` | `Segment::put` | `a_recovered_primary_fences_the_old_one`, and the chaos test (a stale primary commits). |
| Write quorum 3 instead of 4 | `WRITE_Q` | `quorum_arithmetic` (disjoint quorums exist), `zone_failures_match_the_table`, `a_recovered_primary_fences_the_old_one`. |
| Make the VDL equal the VCL | `Primary::advance` | `vdl_stops_at_a_consistency_point` and the chaos test. |
| Do not truncate above the VDL during recovery | `Primary::recover` | `vdl_stops_at_a_consistency_point` (the half-finished split survives) and the chaos test. |
| A returning segment skips the recorded truncations | `Volume::restore_segment` | `a_segment_that_was_down_catches_up_and_forgets_stray_records` (the stray record conflicts with the new one). |
| Do not repair after recovery | `Primary::recover` | `recovery_repairs_segments_that_missed_records`. The first version of the suite did not catch this; I added that test after the mutation passed. |
| Let the SCL jump over a hole | `Segment::put` | `segment_is_idempotent_and_order_independent` and the chaos test. |

## Questions you should now be able to answer

1. Why does a read quorum of 3 see every write acknowledged by a quorum of 4, out of 6?
2. Why would a write quorum of 3 let two primaries both commit?
3. Why six segments in three zones, and what do you lose if you use three segments in three zones?
4. What is the difference between the SCL, the VCL and the VDL? Which one does a segment know?
5. Why can the VCL be 6 while the VDL is 4, and what does a reader see at read point 6?
6. A record is stored on a segment but its acknowledgement was lost. What does the primary do, and why is that safe?
7. Why must a segment that was down apply the recorded truncations before it serves anything?
8. Why does recovery choose an epoch higher than any it has seen, and how does that stop a partitioned primary?
9. What does `gc(200)` change about a read at LSN 150, and what must the primary know before it allows that?
10. Why is `Op::Add` a better test operation than `Op::Set`?
11. Recovery keeps an unacknowledged record in one case and discards it in another. Which are they, and why are both correct?

## What this does not do

- **A real network or real disks.** Messages are function calls that may be dropped. There are no latencies, no partial writes, no
  fsync, and no byte-level segment format.
- **A real page and a buffer pool.** A page is eight integers. The compute node has no cache, no dirty pages and no eviction,
  although that is the part that makes the design pay off (eviction never has to write).
- **Many protection groups.** A real volume is a sequence of 10 GB segments, each with its own six replicas, and the VCL and VDL cover
  all of them with per-group backlinks. Here there is one group.
- **Read replicas.** Aurora readers receive the redo stream from the writer and apply it to their own cache; this crate has no second
  compute node.
- **Neon's layer files, branching and a separate WAL tier.** There are no image layers and delta layers organised by key range, and no
  branches, though `gc(floor)` shows the mechanism they depend on.
- **Membership change.** A failed segment is not replaced by a new one; it just comes back. Aurora changes membership with
  quorum sets that span the old and new members at once (compare joint consensus in `cb-raft-membership-snapshots-multiraft`).
- **Transactions.** The log has no commit records, no undo, and no locks. Everything above the page, from MVCC to rollback, is the
  database engine's job and is in other recipes.
