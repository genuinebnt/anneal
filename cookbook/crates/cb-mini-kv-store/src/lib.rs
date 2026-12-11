//! CAPSTONE 01 (database): an LSM-tree-lite key-value store: WAL + memtable + SSTables with bloom filters + k-way merge compaction.
//! LEVEL: capstone
//! Use in: embedded storage engines, durable job/state stores, the DBMS roadmap; combines bytes, IO, errors, heaps, model tests.   Run: cargo run --release -p cb-mini-kv-store
//!
//! WHAT: writes go to a write-ahead log (WAL, [len][crc32][payload] frames) and then to an in-memory sorted memtable (BTreeMap; a delete
//! is a TOMBSTONE, i.e. `None`, because older files may still hold the key). When the memtable grows past a threshold it is FLUSHED into an
//! immutable SSTable file: sorted records, a SPARSE index (one key per 16 records, so memory stays small) and a BLOOM filter.
//! WHY: appends and sequential writes are the fastest thing disks do; sorting once per flush gives binary-searchable files without ever
//! updating in place. Reads pay for that: they check the memtable, then SSTables newest to oldest, and the bloom filter lets a read skip
//! a file that definitely lacks the key. COMPACTION merges all tables with a BinaryHeap (k-way merge), keeping only the newest version of
//! each key and dropping tombstones (safe only because nothing older remains). RECOVERY = reopen the directory: load tables, replay the
//! WAL, stop at the first torn/corrupt frame and truncate it away. A WAL reset after a flush is safe to crash through: replay is idempotent.
//! A frame header with length 0 also ends the log: a tail of zeros would otherwise pass the checksum, because the CRC32 of nothing is 0.
//! Compaction deletes the old tables OLDEST FIRST and forgets each one only after its file is gone, so a delete that fails leaves the open
//! store, like the directory, with every table that still matters.
//! A log append that fails is cut back off the log, so later writes never sit behind half a frame; if even that fails, the log refuses
//! more writes. The directory is synced after a table is renamed into place (before the log is emptied) and after each delete. Once a
//! write is logged and applied it has happened: a failed automatic flush is counted and retried by the next write, not returned.
//! A log reset (after a flush) is synced, so a crash cannot revive old frames under newer ones: `cb-crash-consistency-fault-fs` found that bug.
//! Opening a table also checks that its index offsets rise and stay inside the data. NOT promised: the log itself is never synced, so
//! an acknowledged write can still be lost when the power fails.
//! VERIFIED by a model test: thousands of seeded random operations (put/delete/get/scan/flush/compact/crash/torn-tail) against a BTreeMap.
//! COMMON USES: RocksDB/LevelDB/Cassandra/ScyllaDB storage engines, Kafka-style commit logs, embedded state in stream processors, sled-like
//! stores, search-index segments (Lucene merges), time-series ingest (write-optimised), any "append fast, compact later" system.
//! Read: https://github.com/skyzh/mini-lsm , https://github.com/google/leveldb/blob/main/doc/impl.md , https://docs.rs/crc32fast

// Read the modules in the order a write travels: bytes and records, the log, then the table files with their bloom
// filters, the merge, and the store that ties them together. The checks are in checks/.
mod bloom; // the bloom filter a table carries
pub mod checks;
mod error; // KvError and Result
mod merge; // the k-way merge behind compaction
mod record; // key/value types, CRC32, bounds-checked decoding, the record layout
mod sstable; // immutable sorted table files and the directory sync
mod store; // memtable + log + tables: put, get, scan, flush, compact, recovery
mod wal; // the write-ahead log: frames, replay, torn tails

pub use error::{KvError, Result};
pub use store::Store;
