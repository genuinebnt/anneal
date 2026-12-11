//! RECIPE 4113 (database): WiscKey, key-value separation in a log-structured merge tree.
//! LEVEL: advanced
//! Use in: understanding why RocksDB BlobDB, TiKV's Titan, Badger and HashiCorp-style stores keep large values out of the LSM tree,
//! what it buys (write amplification) and what it costs (range scans, garbage collection, a second recovery path).
//! Run: cargo run --release -p cb-wisckey-kv-separation
//!
//! WHAT: one store, built twice from the same parts, so the comparison is fair.
//! * `lsm.rs`: a leveled LSM tree over 8-byte keys: a memtable, tiered level-0 runs, sorted levels that grow by a fixed ratio, whole-level
//!   merges that drop tombstones at the bottom, point reads and merged range scans. Every byte it writes and reads is counted.
//! * `vlog.rs`: the value log. Records are `[key][flag][length][value][checksum]` appended at the head. It is the write-ahead log
//!   (a put is durable once its record is synced) and, for separated values, the home of the value.
//! * `db.rs`: the store. With `threshold = usize::MAX` values stay in the LSM tree, which is the baseline; with `threshold = 0` every value is
//!   separated and the tree holds only a pointer. `gc_chunk` reclaims the log from its tail by checking each record against the tree,
//!   `recover` replays the log from the last flush point, and scans can read their pointers one by one or as a sorted batch.
//!
//! The tests check the store against a `BTreeMap` through random operations and compactions in every mode, crash it with a torn log
//! tail at random points (including in the middle of garbage collection), and recover.
//!
//! COMMON USES: RocksDB BlobDB, TiKV Titan, Badger (Dgraph), BadgerDB-derived stores, Bitcask-style stores, ScyllaDB and Cassandra
//! large-value tuning advice, and every key-value store with a "large value" option.
//! Read: https://www.usenix.org/conference/fast16/technical-sessions/presentation/lu (Lu et al., "WiscKey: Separating Keys from
//! Values in SSD-conscious Storage", FAST 2016), https://rocksdb.org/blog/2021/05/26/integrated-blob-db.html and
//! https://docs.pingcap.com/tidb/stable/titan-overview
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod db;
pub mod lsm;
pub mod vlog;
