//! RECIPE 4112 (database): full-page writes, the doublewrite buffer, crash recovery and point-in-time recovery.
//! LEVEL: advanced
//! Use in: understanding why Postgres logs a whole page after every checkpoint, why InnoDB writes every page twice, what a base backup
//! really is, and how "restore to 14:03 yesterday" and "restore to just before the bad DELETE" work.
//! Run: cargo run --release -p cb-full-page-writes-pitr
//!
//! WHAT: a small storage engine whose pages can be torn by a crash, and the machinery that makes that survivable.
//! * `page.rs`: a page of eight sectors (one 8-byte sector is the unit the disk writes atomically). Sector 0 holds the page LSN and a
//!   checksum of the other seven, so a write that reached only some sectors is detected.
//! * `wal.rs`: the log. Delta records (change slot 3 of page 9 by +5) are tiny but only valid on an intact page; image records hold a
//!   whole page. `Add` is not idempotent, so applying a delta twice or to a stale page is visible.
//! * `engine.rs`: a buffer pool over a disk, WAL-before-data, checkpoints, a background page writer, and a crash injector that tears
//!   the Nth page write at the sectors you choose. Three protection modes: none, full-page writes, doublewrite.
//! * `recover.rs`: crash recovery: restore from the doublewrite area if needed, then redo from the checkpoint using page LSNs to skip
//!   what the page already has.
//! * `pitr.rs`: a fuzzy base backup taken while the database runs, a WAL archive that lags the log by whole segments, recovery
//!   targets (LSN, time, transaction, named restore point), promotion to a new timeline, and restores that follow the timeline history.
//!
//! The tests tear thousands of page writes at random and require recovery to equal an oracle that replays the durable log.
//!
//! COMMON USES: PostgreSQL (`full_page_writes`, `pg_basebackup`, `archive_command`, `recovery_target_*`, timelines), MySQL InnoDB
//! (doublewrite buffer), SQLite (journal modes), and every backup tool built on WAL archiving (pgBackRest, Barman, WAL-G).
//! Read: https://www.postgresql.org/docs/current/continuous-archiving.html,
//! https://www.postgresql.org/docs/current/wal-reliability.html and
//! https://dev.mysql.com/doc/refman/8.0/en/innodb-doublewrite-buffer.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod engine;
pub mod page;
pub mod pitr;
pub mod recover;
pub mod wal;
