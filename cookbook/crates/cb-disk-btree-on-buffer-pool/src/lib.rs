//! RECIPE 4100 (database): an on-disk B+tree over a pin/unpin buffer pool: page layout, splits and merges, latch crabbing, range iterators, redo WAL.
//! LEVEL: advanced
//! Use in: the index of every page-oriented database (InnoDB, PostgreSQL, SQLite, BusTub); the classic "build a B+tree" interview.   Run: cargo run --release -p cb-disk-btree-on-buffer-pool
//!
//! WHAT: the in-memory `bplus_tree` recipe shows the algorithm; this one puts it where it lives. Nodes are fixed-size PAGES
//! (256 bytes here, so a page holds 14 entries and a few thousand keys make a tree several levels deep). Pages are never
//! reached by pointer: a child is a page id, fetched through a BUFFER POOL that pins it into a frame, latches it, and writes it
//! back when it is evicted. The tree therefore works with a pool far smaller than the file, which is the point of a disk index.
//! * PAGE LAYOUT (`page.rs`): header (kind, count, LSN, aux), then 16-byte entries. Leaves chain by next-leaf id; an internal
//!   page with n separators has n + 1 children. Page 0 is the META page holding the root id, so the root can move (split,
//!   collapse) under the same latching rules as any other page.
//! * BUFFER POOL (`pool.rs`): pin counts, CLOCK replacement, dirty write-back, and a guard type whose Drop unlatches and unpins.
//! * SPLIT AND MERGE (`tree.rs`): an overfull node splits in half and pushes a separator up, possibly to a new root; an
//!   underfull node merges with a sibling if the two fit in one page, else takes entries from it. Freed pages are zeroed and
//!   reused.
//! * LATCH CRABBING: writers latch top-down and drop ancestor latches as soon as a child is safe (cannot split / cannot
//!   underflow); readers go hand over hand. Iterators hold no latch between leaves and reseek from the root.
//! * RECOVERY (`wal.rs`): each operation appends ONE record of the full images of every page it changed and syncs before it
//!   unlatches. Recovery redoes images whose LSN is newer than the page on disk. No undo is needed: no dirty page of an
//!   unfinished operation can be written (it is pinned and latched), and the pool asserts the WAL rule before every write.
//!
//! Checked: an oracle test against `BTreeMap` on random operations with tiny nodes (so merges and root changes happen
//! constantly) and a 4-frame pool, with every structural invariant verified after each step (sorted keys, separator ranges,
//! fill factors, uniform depth, leaf chain equals key order, no leaked page, no stray pin); range queries against
//! `BTreeMap::range`; a crash at EVERY disk event of a recorded run (with torn log tails) that must recover to exactly the
//! operations whose log record was durable; eight threads sharing leaves with disjoint keys, then overlapping keys with
//! readers running; and a real file on disk.
//!
//! LIMITS (see README): fixed 8-byte keys and values, one global log lock, a log record per operation (no group commit), no
//! optimistic descent, no free-space map, no checksums on data pages (a torn page is repaired from the full page images in the log,
//! not detected; the crash tester `cb-crash-consistency-fault-fs` checks that with 64-byte sectors).
//!
//! COMMON USES: PostgreSQL btree (nbtree), InnoDB clustered and secondary indexes, SQLite tables and indexes, LMDB (copy-on-write
//! variant), every filesystem directory index (ext4 htree, XFS, btrfs).
//! Read: https://www.cs.cmu.edu/~15445/ (index and index concurrency lectures, BusTub B+tree project) and
//! https://www.cs.cmu.edu/~15445/papers/ (Graefe, "A Survey of B-Tree Locking Techniques", ACM TODS 2010)

// Reading order: storage, latch, page, wal, pool, tree.
mod latch; // reader/writer latch not tied to a borrow
pub mod page; // the byte layout and decode/encode
mod pool; // pin, latch, evict
pub mod rng; // seeded generator for tests and demos
pub mod storage; // MemStorage (crash replay) and FileStorage
mod tree; // crabbing, split, merge, check
mod wal; // page-image redo log

pub use pool::{BufferPool, PoolStats};
pub use storage::{FileStorage, MemStorage, PAGE_SIZE, Storage};
pub use tree::{BTree, Params, Range, Shape};
pub use wal::Wal;
