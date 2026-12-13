# cb-dbtest-recovery

How to test crash recovery: logging, checkpoints, torn pages, backups, point-in-time restore. Systems under test:
`cb-full-page-writes-pitr` (an engine with a log, checkpoints, page tearing and three protection modes) and the explorer of
`cb-crash-consistency-fault-fs` (every legal disk state after a crash).

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-recovery -- --nocapture
```

## Reading order

| File | Property |
|---|---|
| `src/lib.rs` | `Driver` (a random workload that records, outside the engine, each change it made) and `oracle`. |
| `tests/oracle_and_wal_rule.rs` | Recovered state = durable log replayed from nothing; the WAL rule; fail-stop. |
| `tests/idempotence_and_chaos.rs` | Redo idempotence, a crash at every prefix of recovery, recover-twice, and the kill-and-recover chaos loop. |
| `tests/own_protocol.rs` | Write your own crash test: a journaled in-place update checked over every reachable disk state. |
| `tests/pitr_sweep.rs` | Point-in-time restore to every LSN. |

## The five questions of recovery testing

### 1. What is the right answer? An oracle outside the engine

After a crash, "correct" means: the state that results from applying every change whose log record was durable, and nothing else.
The oracle in `lib.rs` is eight lines: start from empty pages, apply the recorded changes up to the durable LSN. It never reads the
engine's pages or its log, because a recovery bug that corrupts the log would corrupt an oracle built from it. The `Driver` records what
it did in its own memory. Over 400 seeds and three protection modes, with a crash that tears a page write at random sectors:

- `Protect::FullPageWrites` and `Protect::Doublewrite` recover **all 400** crashes to exactly the oracle's state.
- `Protect::None` recovers 145 and **fail-stops** on the other 255 with `TornPage`: the log has only small deltas, the page is torn, and
  it cannot be repaired.

### 2. What must never be true? The write-ahead-log rule

An invariant that holds in every reachable state needs no oracle: no page on disk carries a change that the durable log lacks. If a page
is ahead of the log, a crash leaves a change that cannot be redone or undone. The test checks every intact disk page after 300 x 3
random crashes, and that the checkpoint's redo pointer is inside the log.

### 3. What may fail loudly? Fail-stop

Recovery must either produce the right state or refuse. A test that only asserts "the state is right" when recovery returns `Ok`
passes a recovery that returns garbage by mistake; so the test also asserts what happens on `Err`: allowed only in the unprotected mode,
only as `TornPage`, and the count of failures must be above zero, or the crash injector is too gentle to have proved anything about the
protected modes. (A protected mode that failed a torn page would fail the test.)

### 4. Does it survive another crash? Idempotence

Recovery itself can crash, and the next recovery starts from what the first left. Redo must therefore be **idempotent**: applying it again
changes nothing. The mechanism is the page LSN: skip a record if the page already has it. Tests:

- redo, then redo again: equal;
- redo only the first `cut` records, "crash", then redo everything, for **every** `cut` from 0 to the end of the log: the same final
  state each time (this is the crash at every prefix of recovery);
- recover, crash immediately, recover again: the data is unchanged.

All three run in all three modes, and the reason is in the mutation table: with full-page writes each page's first change after a
checkpoint is a whole image, which resets the page and **hides** a missing LSN test. Only the plain-delta mode exposes it.

### 5. Does damage accumulate? The chaos loop

RocksDB's crash test runs its stress tool, kills it, restarts, verifies, and repeats; Jepsen's kill nemesis does the same to clusters. Here:
30 rounds of work, an injected crash with a torn page at a random mask, recovery, a comparison with the oracle, on the **same database**, in two
modes and 25 seeds. A leftover from one recovery (a stale doublewrite copy, a wrong redo pointer) shows up in a later round. The driver must
`forget_after` the durable end of the log: after a crash the lost tail's LSNs are reused, and an oracle that remembered the lost changes would
disagree with a correct engine.

### 6. Write your own crash test

`own_protocol.rs` uses the explorer on a protocol invented in the test: update a 24-byte value in place, protected by a journal. You write
two things: the **trace** (create, write, fsync, markers where the caller is told "done") and the **check** (recovery, then "the value is
the old one or the new one, never a mixture, and the new one if the update was acknowledged"). Results:

| Protocol | Result |
|---|---|
| No journal | 6 failing states, first: `torn value: "NEW VALUe old value old!"` (a crash in the middle of the in-place write) |
| Journal written but not fsynced before the in-place write | 96 failing states. The journal's own bytes are partly lost, so there is nothing valid to redo from, and the data is torn. |
| fsync journal, fsync directory, write, fsync data, truncate | clean: 26 states checked at 15 crash points |

The first thing to check in such a test is that it can fail: two of the three variants are broken on purpose.

### 7. Sweep every target

A point-in-time restore has a parameter. One example target proves little. The sweep restores to every LSN from the end of the backup to the
end of the log (dozens of targets here), in two modes, and compares each with the oracle at that LSN: a target in the middle of a transaction, on a
commit, on a checkpoint, on a full-page image. It also checks the two refusals: a target before the backup ended (an inconsistent
database) and a target past the end of the archive.

## Break it yourself (mutation results)

| Change | Where | Caught by |
|---|---|---|
| Redo applies deltas without the page-LSN test | `replay` | the oracle test, the idempotence test, the chaos loop. **The idempotence test did not catch it until it ran in `Protect::None` too.** |
| Doublewrite copy never restored | `recover` | the oracle test and the chaos loop |
| Redo starts one record after the checkpoint's redo pointer | `recover` | the oracle test and the chaos loop |
| The first change after a checkpoint no longer logs a full-page image | `Db::write` | oracle test, recover-twice, chaos loop |
| PITR stops one record early | `restore` | the sweep only |

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| Kill and recover loop | RocksDB `db_crash_test.py` (black-box: kill at random; white-box: kill at named points); PostgreSQL's `src/test/recovery` TAP tests stop a node with `pg_ctl stop -m immediate`, restart it, and check. |
| Crash-state enumeration | ALICE (Pillai et al.), CrashMonkey, SQLite's crash tests with a simulated VFS that loses unsynced writes. |
| Torn pages | PostgreSQL `full_page_writes`; InnoDB doublewrite buffer; SQLite journal modes. |
| Idempotent redo, page LSN | ARIES; PostgreSQL redo compares the page LSN with the record's. |
| PITR sweeps | PostgreSQL `recovery_target_lsn`, `recovery_target_time`, `recovery_target_name`; the TAP tests restore to several targets and compare. |

## Questions you should now be able to answer

1. Why must the oracle not read the engine's log? What does it read instead?
2. State the write-ahead-log rule as a property of a disk image after a crash.
3. When is it correct for recovery to return an error? What must a test assert about the error?
4. Why does redo need the page LSN? In which mode is the LSN test hidden, and why?
5. List the three tests of recovery's own crash safety.
6. After a crash, the driver "forgets" the tail of its record. Why?
7. Your crash-state explorer reports 0 failures. What two checks tell you it was able to fail?
8. Why is a PITR test over one target weak, and what does the sweep add?

## What this does not do

- The engine is redo-only: there is no undo, no abort, no CLRs. Uncommitted changes that reached the log are replayed by recovery (the
  oracle does the same). `aries_recovery` and `cb-logging-schemes-group-commit` have undo.
- No real files: the disk is in memory with a tear injector. `cb-dbtest-storage` and the explorer use real files.
- Concurrency during recovery and during backup is not tested.
