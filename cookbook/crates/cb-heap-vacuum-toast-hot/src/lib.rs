//! RECIPE 4106 (database): the PostgreSQL heap: MVCC tuple versions, HOT updates, pruning, VACUUM and TOAST.
//! LEVEL: advanced
//! Use in: understanding table bloat, why autovacuum exists, why `UPDATE` is not in place, and why wide rows behave differently in
//! Postgres.   Run: cargo run --release -p cb-heap-vacuum-toast-hot
//!
//! WHAT: a model of how PostgreSQL stores and cleans up rows.
//! * `heap.rs`: slotted pages of tuple versions (`xmin`, `xmax`, a link to the next version), two indexes, snapshot visibility,
//!   HEAP-ONLY TUPLE (HOT) updates that add no index entry, page PRUNING (a dead prefix of a chain is removed and the root
//!   becomes a redirect), and VACUUM in its phases: prune, remove index entries that name dead stubs, free the stubs, freeze,
//!   delete orphaned toast chunks.
//! * `toast.rs`: values over a threshold are compressed and, if still large, stored in a side table in chunks; the row keeps a pointer.
//! * `mvcc.rs`: the commit log and snapshots, including the horizon VACUUM must respect and what happens when the log is truncated.
//!
//! WHY: an UPDATE writes a NEW version and leaves the old one for readers that still need it. Something must later find the
//! versions nobody can see and reclaim them, without breaking the indexes that point at them. This crate runs that machinery and
//! checks it against a model, including a long-running snapshot that VACUUM must not undercut.
//!
//! COMMON USES: PostgreSQL (and the forks that keep its heap: Greenplum, Redshift's lineage, YugabyteDB's YSQL layer), tuning
//! `autovacuum`, `fillfactor` and TOAST storage, explaining bloat and transaction-id wraparound in interviews.
//! Read: https://www.postgresql.org/docs/current/routine-vacuuming.html ,
//! https://www.postgresql.org/docs/current/storage-hot.html and https://www.postgresql.org/docs/current/storage-toast.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod heap;
pub mod mvcc;
pub mod toast;
