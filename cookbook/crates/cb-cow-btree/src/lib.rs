//! RECIPE 4105 (database): a copy-on-write B+tree (the LMDB and redb design).
//! LEVEL: advanced
//! Use in: understanding LMDB, redb, BoltDB and the append-only trees behind CouchDB and Btrfs; building an embedded store with
//! snapshot reads and no write-ahead log.   Run: cargo run --release -p cb-cow-btree
//!
//! WHAT: a B+tree that NEVER overwrites a page that a committed version of the tree can reach. A write copies the leaf it changes,
//! then the parent that points to the leaf, and so on up to the root (the "path copy"), and the commit is one tiny write: a
//! META PAGE that names the new root. Two meta pages alternate (transaction id parity), each carrying a checksum, so a crash
//! leaves either the old root or the new root and never a mixture. There is no write-ahead log and no recovery step: opening the
//! file means reading two pages and taking the newer valid one.
//! * `disk.rs`: a page file with an explicit sync barrier and a crash model (any subset of unsynced writes survives, the last
//!   may be torn).
//! * `tree.rs`: the tree, the write transaction, snapshot readers, the persistent freelist and its reuse rule.
//! * `crashtest.rs`: enumerates crash states of a workload and checks each opens to a committed version.
//!
//! WHY it is attractive: readers take a snapshot by remembering a root, so they never block and never see a half-written change;
//! a crash needs no replay. WHAT it costs: every write rewrites a whole root-to-leaf path (write amplification of height x page
//! size), pages must be recycled by a freelist that knows which readers still need them, and there are no leaf sibling
//! pointers (a pointer change would copy the neighbour too), so range scans keep a stack.
//!
//! COMMON USES: LMDB (OpenLDAP, Monero, many embedded stores), redb, BoltDB and etcd's bbolt, CouchDB's append-only B-tree,
//! Btrfs and ZFS copy-on-write metadata, persistent data structures in general.
//! Read: https://www.openldap.org/pub/hyc/mdb-paper.pdf (Chu, "MDB: A Memory-Mapped Database and Backend for OpenLDAP"),
//! https://github.com/cberner/redb/blob/master/docs/design.md and https://github.com/etcd-io/bbolt
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod crashtest;
pub mod disk;
pub mod tree;
