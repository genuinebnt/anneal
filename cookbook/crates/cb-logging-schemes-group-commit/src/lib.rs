//! RECIPE 733 (database): Write-ahead logging schemes (physical, logical, physiological), group commit, async commit, log ring buffer, checkpoints.
//! LEVEL: advanced
//! Use in: any durable store: what goes into a log record, how commits share an fsync, how checkpoints bound recovery time.   Run: cargo run --release -p cb-logging-schemes-group-commit
//!
//! PART 1, WHAT TO LOG. A toy store of 16 pages x 512 slots (4 KB pages) is updated by serial transactions (Add / Set /
//! SetSeq on a key). The same workload is logged three ways:
//! * PHYSICAL: before and after IMAGE of the whole page per update (~8 KB). Redo is a memcpy, trivially idempotent, but
//!   the log is huge and the format is tied to the page layout.
//! * PHYSIOLOGICAL (ARIES): page id + slot + a LOGICAL operation inside the page (`Add(delta)` or `Set(before, after)`),
//!   ~30 bytes. Page layout inside the page may be reorganised freely, every record touches one page, and the page LSN makes
//!   redo idempotent: apply only if `page.lsn < record.lsn`.
//! * LOGICAL (command logging, VoltDB-style): one record per transaction at COMMIT carrying the commands (~13 bytes each).
//!   Tiny log, but recovery must RE-EXECUTE the commands on a transaction-consistent snapshot, in order, exactly once, with no
//!   steal (the disk never sees uncommitted data, because the log cannot undo anything). Hazards demonstrated and asserted:
//!   replaying twice double-applies, and NONDETERMINISTIC commands (here `SetSeq`, a sequence value that aborted
//!   transactions also consumed; the same issue arises with NOW(), RANDOM(), triggers) re-execute differently, so a
//!   safe logical log records the RESOLVED values (`Set(key, 2)`), which is what the recovery tests use.
//! * RECOVERY (physical / physiological): analysis finds the transactions with a commit or end record, REDO repeats history from the
//!   redo start point (page LSN test), UNDO removes losers newest-first using before values; an abort writes compensation
//!   records (CLRs, redo-only) and an end record, and undo skips what was already compensated. Disk pages are STOLEN at
//!   random (uncommitted data reaches disk) and the log is forced at commit (no-force for pages), under the WAL rule.
//!   Serial transactions keep the undo simple (only the last transaction can be a loser); `aries_recovery` has the
//!   concurrent version and crashes during recovery itself.
//! * CRASH TEST: for each scheme x checkpoint policy, 150 random workloads are crashed at 12 random events each (every log
//!   append / flush / page write / checkpoint step is an event); the recovered state must equal "exactly the transactions
//!   whose commit record reached the durable log", no more, no less.
//! * CHECKPOINTS bound recovery. BLOCKING: stop, flush every dirty page, then redo starts at the checkpoint. SHARP: the same
//!   but only at a transaction boundary (transaction-consistent; the only kind logical logging can use, as a snapshot). FUZZY: no
//!   flush; record the dirty page table and the active transactions; REDO START = min(recLSN of dirty pages) and the log may
//!   be truncated below min(redo start, first LSN of any active transaction) (undo still needs those records).
//! PART 2, GROUP COMMIT with real threads. Each commit must wait for its record to be fsynced. One fsync per commit caps
//! throughput at 1 / fsync-time; with a LEADER/FOLLOWER protocol the first committer fsyncs everything appended so far while
//! the others wait on a condition variable, so a batch costs one fsync. Fsync is simulated (1 ms sleep inside a single-queue
//! device); throughput is printed but never asserted (batching is asserted via fsync counts). A device crash is injected at the n-th fsync (batch lost, or durable but unacknowledged); every ACKNOWLEDGED commit must be in
//! the durable set. ASYNCHRONOUS COMMIT acknowledges before the flush: higher throughput but a window of acknowledged commits that a crash
//! loses (asserted on a scripted run), like PostgreSQL's synchronous_commit = off.
//! PART 3, LOG BUFFER RING: writers claim space with an atomic `fetch_add` on the LSN (LSN = word offset), copy their record into a
//! ring of atomics, then publish it by storing the header last; a flusher consumes the contiguous completed prefix and writers
//! back-pressure when the ring is full (Aether / InnoDB / PostgreSQL WAL insertion all do variants of this). 8 threads fill a small ring many times
//! over and the flushed stream is verified record by record.
//!
//! COMMON USES: PostgreSQL WAL (physiological + full page images after checkpoints, group commit via commit_delay, async commit),
//! MySQL InnoDB redo log, SQLite WAL, VoltDB command logging, SQL Server log buffer, Kafka-style log append with batched fsync.
//! Course: CMU 15-445 Lecture 21 (database logging) and the CMU 15-721 logging / recovery lectures.
//! Read: "ARIES: A Transaction Recovery Method Supporting Fine-Granularity Locking" (Mohan et al., 1992) https://web.stanford.edu/class/cs345d-01/rl/aries.pdf ,
//! PostgreSQL WAL asynchronous commit docs https://www.postgresql.org/docs/current/wal-async-commit.html , PostgreSQL WAL configuration (checkpoints, commit_delay)
//! https://www.postgresql.org/docs/current/wal-configuration.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the header's order. Part 1: records (the store and the log records), db (logging under each
// scheme, steals, checkpoints, crash points), recovery. Part 2: group_commit. Part 3: ring. The checks for each
// part live under checks/.
mod db; // the logging store: transactions, the WAL rule, checkpoints, crash events
mod group_commit; // a simulated fsync device and the leader / follower commit protocol
mod records; // pages, commands, slot operations, log records, schemes, checkpoint policies
mod recovery; // analysis, redo, undo; and re-execution for the logical log
mod ring; // the log buffer ring: atomic LSN allocation, publish the header last

pub mod checks;
