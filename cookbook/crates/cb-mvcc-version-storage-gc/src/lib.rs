//! RECIPE 732 (database): MVCC implementation choices: version storage (append-only O2N/N2O, time-travel, delta), garbage collection, index pointers.
//! LEVEL: advanced
//! Use in: choosing or building the storage layer of an MVCC engine (PostgreSQL vs Oracle/MySQL vs Hekaton vs HyPer styles).   Run: cargo run --release -p cb-mvcc-version-storage-gc
//!
//! Wu et al. ("An Empirical Evaluation of In-Memory Multi-Version Concurrency Control") split an MVCC engine into four
//! independent design decisions. This recipe implements each decision as a swappable part and runs the SAME random
//! histories through every combination, comparing every read with a trivial oracle.
//! * CONCURRENCY CONTROL (2 variants): MVTO, multi-version timestamp ordering. A transaction's timestamp is its version stamp;
//!   writes create uncommitted versions in place (`begin = Tx(id)`), a write aborts if a younger transaction already read the
//!   newest version (`rts`) or a newer version exists; a reader that meets another transaction's uncommitted version in its
//!   past aborts (no-wait). MVOCC-lite: snapshot reads at the last commit timestamp, writes buffered privately, first-committer-
//!   wins validation at commit, then install with a fresh commit timestamp.
//! * COMMIT-TIMESTAMP LOOKUP: version `begin`/`end` fields hold either a timestamp or `Tx(id)`. A reader resolves `Tx(id)`
//!   through the TRANSACTION TABLE (id -> timestamp + Active/Committed/Aborted), so commit is O(1) and needs no pass over
//!   the written versions (Hekaton does this and post-processes lazily; here garbage collection rewrites the stamps).
//!   VISIBILITY: a version is visible to timestamp t if begin <= t < end after resolution; own uncommitted versions are always
//!   visible to their writer (READ-YOUR-WRITES).
//! * VERSION STORAGE (4 variants, rows have 8 columns, updates change one):
//!     APPEND-ONLY O2N  all versions in one chain, oldest first: new versions are cheap to add, current reads walk the chain;
//!     APPEND-ONLY N2O  newest first (PostgreSQL-like order for current reads), old snapshots walk far;
//!     TIME-TRAVEL      main table keeps the newest full version, older ones are copied to a separate version table;
//!     DELTA            main table keeps the newest full row, older versions are UNDO RECORDS (changed columns only) that a
//!                      reader applies backwards to reconstruct an old row (Oracle undo, MySQL rollback segment). Smallest space,
//!                      costly old reads.
//! * GARBAGE COLLECTION: a version is dead when its `end` committed at or before the WATERMARK = oldest active snapshot (nobody
//!   can ever see it). COOPERATIVE tuple-level: a reader unlinks dead versions it walks past (HANA, Hekaton). BACKGROUND VACUUM:
//!   periodically scan every key (PostgreSQL autovacuum; cost proportional to the whole table). EPOCH / transaction-level: a
//!   committing transaction queues the keys it superseded and they are cleaned once the watermark passes its timestamp, visiting
//!   only touched keys. One long-lived snapshot pins the watermark and every strategy bloats equally: the real fix is shorter
//!   transactions.
//! * INDEXES: PHYSICAL pointers (secondary index entry = address of a version) force every update that moves the newest version
//!   (append-only) to touch ALL secondary indexes; LOGICAL pointers (entry = primary key) leave them alone when no indexed
//!   column changed, at the price of an extra primary-index probe per lookup. The recipe verifies a logical secondary index
//!   (a superset of entries, filtered by visibility) against a scan and counts maintenance writes for both.
//! * Checks: 1000 random histories x 2 CC x 4 storages x 4 GC modes (32000 runs) all return exactly the oracle's reads and all
//!   storages produce identical outcome traces; before and after every GC pass every active transaction's reads are unchanged
//!   (GC never removes a visible version); with no active transaction a full vacuum leaves exactly one version per key.
//!
//! COMMON USES: PostgreSQL (append-only, vacuum), Oracle / MySQL InnoDB (delta undo), MS SQL Server tempdb version store
//! (time-travel style), Hekaton / HyPer / Peloton (in-memory), SAP HANA; any store that keeps old versions for readers.
//! Course: CMU 15-445 Lecture 20 (multi-version concurrency control) and CMU 15-721 (MVCC / Hekaton lectures).
//! Read: "An Empirical Evaluation of In-Memory Multi-Version Concurrency Control" (Wu et al., VLDB 2017) https://www.vldb.org/pvldb/vol10/p781-Wu.pdf ,
//! "High-Performance Concurrency Control Mechanisms for Main-Memory Databases" (Larson et al., Hekaton) https://www.vldb.org/pvldb/vol5/p298_per-akelarson_vldb2012.pdf
#![allow(clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was

// Reading order: visibility (the transaction table), the four storage schemes behind one trait, the engine and its
// garbage collection, then the checks. Each part uses only the parts before it.
pub mod checks;
mod engine; // MVTO and MVOCC-lite transactions, the oracle, the secondary index, and GC
mod storage; // the Storage trait and its four schemes
mod visibility; // stamps, the transaction table, the visibility rule

pub use engine::{Cc, Eng, Gc, Kind};
pub use storage::{Lookup, Scheme, Storage, make_store};
pub use visibility::{Entry, Stamp, TxState, TxTable, Vis, visible};

/// A timestamp.
pub type Ts = u64;
/// Columns per row. An update changes one of them.
pub const COLS: usize = 8;
/// A row.
pub type Row = [i64; COLS];
