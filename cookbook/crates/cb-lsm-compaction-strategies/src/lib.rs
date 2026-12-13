//! RECIPE 703 (database): LSM compaction strategies (leveled, size-tiered, lazy leveling, FIFO) with exact amplification accounting and Monkey-style bloom filters.
//! LEVEL: advanced
//! Use in: choosing and tuning the compaction policy of an LSM key-value store or log-structured table.   Run: cargo run --release -p cb-lsm-compaction-strategies
//! COMMON USES: leveled compaction is RocksDB/LevelDB's default, size-tiered is Cassandra's STCS (and RocksDB "universal"),
//! FIFO/TTL tables are used for time-series and cache-like data (RocksDB FIFO compaction, Cassandra TWCS is the windowed
//! cousin), and lazy leveling / Monkey bloom-filter allocation come from the Dostoevsky and Monkey research on tuning LSM-trees.
//! Course: CMU 15-445 Intro to Database Systems, Lecture 05 (Storage Models and the LSM tree; see also CMU 15-746 Storage Systems).

//!
//! WHAT: an LSM tree buffers writes in a memtable, flushes it as an immutable sorted run (SSTable) and relies on COMPACTION to
//! keep the number of runs a read must visit small. Compaction policy trades three amplifications against each other:
//!   WRITE amp  = entries written to storage (flushes + compaction output) / user writes,
//!   READ amp   = table reads (IOs) per point lookup (a run is only read when its key range and its bloom filter admit the key),
//!   SPACE amp  = entries stored / live distinct keys (overwritten values and tombstones that compaction has not yet purged).
//! POLICIES (size ratio T = 4, memtable M = 128 entries; runs here are whole sorted runs, the analysis model of Monkey and
//! Dostoevsky; RocksDB compacts file-sized slices of a level but has the same asymptotics):
//! * LEVELED: one run per level, level i holds up to M*T^(i+1); a run merging into the next level rewrites it, so each entry is
//!   rewritten about T/2 times per level: high write amp, minimal space amp, fewest runs to read.
//! * SIZE-TIERED (Cassandra STCS): runs of similar size are bucketed and merged when a bucket has T of them: each entry is
//!   rewritten about once per size class (low write amp), but overlapping runs pile up: more runs per lookup, more space amp.
//! * LAZY LEVELING (Dostoevsky): tiering at every level except the largest, which is leveled: near-tiered write cost and near
//!   leveled space/point-read cost, because most data (and most space waste) lives in the single last-level run.
//! * FIFO/TTL: never merge; drop the oldest run when over a size cap or older than a TTL. Write amp is the minimum possible (every entry is
//!   written once, at flush), and data disappears: right for time-series or caches, wrong for a database of record.
//! TOMBSTONES: a delete is a record. It may be dropped only when no run outside the merge still holds an older version of
//! the key (otherwise the old value would come back from the dead); here this is checked exactly, usually true only when the
//! merge reaches the bottom. BLOOM FILTERS: one per run. With the same total memory, MONKEY allocates fewer bits per key to
//! the big deep runs and more to the small shallow ones (false-positive rate proportional to run size, found by bisection on
//! the Lagrange multiplier), which lowers the sum of false-positive rates, i.e. the IO of lookups for absent keys.
//!
//! VERIFIED: for every policy, on 20k-operation seeded workloads (uniform and zipf, write- and read-heavy), every get matches a
//! `BTreeMap` model, and after EVERY flush (the main workload; every 4th on the others) all keys (present and absent) and a
//! range scan are re-checked, plus structural invariants (level shapes, sorted runs, unique (key, seq) versions). FIFO is held
//! to the weaker contract that it may forget old data but never returns a stale or deleted value. The textbook ordering is
//! asserted: leveled write amp > tiered, leveled space amp < tiered, lazy write amp < leveled, scans cheaper under leveled,
//! point lookups for absent keys: no bloom > uniform bloom > Monkey bloom at equal memory, leveled < tiered with blooms.
//!
//! Read: https://www.cs.umb.edu/~poneil/lsmtree.pdf (O'Neil et al., The Log-Structured Merge-Tree),
//! https://nivdayan.github.io/dostoevsky.pdf (Dayan & Idreos, Dostoevsky: lazy leveling; its sibling paper Monkey derives the
//! bloom allocation), https://github.com/facebook/rocksdb/wiki/Leveled-Compaction and
//! https://github.com/facebook/rocksdb/wiki/Universal-Compaction (RocksDB's two main policies)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order a write travels: bloom (the filter each run carries), sst (one sorted run), tree (the
// memtable, flushes, merges and reads), then compaction (the four policies that decide what to merge and when). The
// checks and the seeded workloads they run live in `checks/`.
mod bloom; // bloom filters and the Monkey allocation of bits per key
mod compaction; // leveled, size-tiered, lazy leveling and FIFO
mod sst; // one immutable sorted run: entries, key range, seq range, filter
mod tree; // the LSM tree: memtable, flush, merge, point lookups, range scans, invariants

pub mod checks;

pub use bloom::{Bloom, monkey_bits_per_key};
pub use checks::{ReadCost, Report};
pub use tree::{FilterMode, Policy, Tree};

/// Memtable capacity in entries.
pub const M: usize = 128;
/// Size ratio between levels, and the fan-in of a tiered merge.
pub const T: usize = 4;
/// Distinct key ranks in the workloads. Written keys are even; odd keys are never written, so they are guaranteed misses.
pub const KEYS: usize = 6000;
const LN2: f64 = std::f64::consts::LN_2;

/// The seeded xorshift generator every workload uses.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The splitmix64 finalizer: the bloom filter's hash.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
