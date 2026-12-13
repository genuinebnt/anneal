//! RECIPE 415 (database): hash indexes (extendible, linear) and compressed bitmap indexes (equality/range encoded, WAH-style).
//! LEVEL: advanced
//! Use in: storage engines, OLAP/column stores, data warehouses, any index choice between B+tree, hash and bitmap.   Run: cargo run --release -p cb-hash-and-bitmap-indexes

//!
//! PART A, DYNAMIC HASH INDEXES: a static hash table must be rebuilt when it outgrows its bucket array; disk-based hash indexes
//! grow incrementally instead. Buckets are PAGES holding at most `cap` entries.
//! * EXTENDIBLE HASHING (Fagin et al.): a DIRECTORY of 2^g pointers (g = global depth) indexed by the low g bits of the hash. Each
//!   bucket has a LOCAL depth l <= g and is shared by 2^(g-l) directory slots. A full bucket SPLITS: if l == g the directory first
//!   DOUBLES (copy itself; cheap, just pointers), then entries are redistributed by bit l and the slots whose bit l is 1 are
//!   re-pointed to the new bucket. A lookup is exactly ONE bucket read (directory is in memory). Deletes merge a bucket with its
//!   buddy (same local depth, differing in bit l-1) when they fit in one page, and the directory halves when possible.
//! * LINEAR HASHING (Litwin): no directory. Buckets are numbered 0..N0*2^level + next. A SPLIT POINTER `next` names the bucket to
//!   split NEXT, regardless of which bucket overflowed: it is split in round-robin order using the next hash bit, and the new
//!   bucket is appended at the end. Address = h mod (N0*2^level), or h mod (N0*2^(level+1)) if that bucket already split this round.
//!   Splits are triggered by LOAD FACTOR (controlled splitting) so overflow chains stay short and the file grows by one bucket
//!   at a time, with no directory and no big pause. Cost: some lookups walk an overflow page.
//! Both are checked against `HashMap` over 30 000 mixed operations with structural invariants verified along the way.
//!
//! PART B, BITMAP INDEXES: for a low-cardinality column, keep one bitmap (1 bit per row) for each distinct value. A predicate becomes
//! word-wide bitwise operations: `A = 3 AND (B = 1 OR NOT C = 0)` is two ORs/ANDs over bitmaps, 64 rows per CPU instruction, with
//! no random row access until the final bitmap is turned into row ids.
//! * EQUALITY-ENCODED: bitmap[v] = rows with value v. Great for `=` and small `IN`; a range of k values ORs k bitmaps.
//! * RANGE-ENCODED: bitmap[v] = rows with value <= v (cumulative). Any range `lo..=hi` costs at most two bitmaps:
//!   `R[hi] AND NOT R[lo-1]`. Cost: the cumulative bitmaps are denser, hence compress worse on unsorted data.
//! * COMPRESSION (WAH-style, word aligned on u64): the bitmap is cut into 63-bit groups; a LITERAL word (top bit 0) stores one
//!   group, a FILL word (top bit 1, next bit = fill value, 62-bit count) stands for up to 2^62 identical all-0 or all-1 groups.
//!   AND/OR/XOR/NOT operate directly on the compressed streams: two cursors advance in lockstep, fill-vs-fill is decided for
//!   a whole run at once, and the output builder merges adjacent fills. Sorted/clustered columns compress to a few words per value.
//! The test builds a 3-column table, evaluates 500 random boolean/range queries on compressed bitmaps and asserts the row ids
//! equal a plain table scan.
//!
//! WHEN TO USE WHAT: B+TREE for range scans, ordering, prefix and unique constraints, unknown workloads (the default; log_fanout n
//! page reads, ordered iteration). HASH for equality-only point lookups on high-cardinality keys (exactly ~1 page read; no order,
//! no ranges). BITMAP for low-cardinality columns (status, country, flag) in read-mostly analytics where many predicates are
//! combined; poor for high cardinality (one bitmap per value) and for heavy concurrent updates (an update rewrites compressed
//! bitmaps, and in Oracle-style systems locks a whole run of rows).
//!
//! COMMON USES: extendible hashing in file systems and hash-based database indexes (e.g. ext3 HTree-like directory ideas, GDBM's
//! on-disk hash); linear hashing in Berkeley DB-style hash access methods and Erlang/OTP `dets`; bitmap indexes in data
//! warehouses (Oracle bitmap indexes), PostgreSQL bitmap heap scans (transient bitmaps), Lucene filter caches and search engines
//! (Roaring), FastBit, Druid/Pinot inverted indexes.
//! Read: Linear hashing https://en.wikipedia.org/wiki/Linear_hashing   Extendible hashing https://en.wikipedia.org/wiki/Extendible_hashing
//!       Bitmap index https://en.wikipedia.org/wiki/Bitmap_index   WAH paper https://sdm.lbl.gov/~kewu/ps/LBNL-49627.pdf
//!       EWAH (Lemire et al.) https://arxiv.org/abs/0901.3751   Roaring https://arxiv.org/abs/1402.6407
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read part A first: the trait below, then extendible and linear, the two ways a disk hash index grows. Then part B:
// wah (compressed bitmaps and the operations on them) and bitmap_index (equality- and range-encoded indexes over a
// table, and the query tree they answer). The checks live in `checks/`.
mod bitmap_index; // equality- and range-encoded bitmap indexes, and boolean queries over them
mod extendible; // extendible hashing: a directory of 2^g slots, buckets split one at a time
mod linear; // linear hashing: no directory, a split pointer walks the buckets in order
mod wah; // WAH-style compressed bitmaps: literal and fill words, AND/OR/NOT without decompressing

pub mod checks;

pub use extendible::Extendible;
pub use linear::Linear;
pub use wah::Wah;

/// The seed the binary starts its generator with.
pub const SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// The seeded xorshift generator. The checks share one, in order, so the binary prints the same numbers every run.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// A bijective 64-bit mixer (splitmix64 finalizer): distinct keys always have distinct hashes, so a bucket can always be split.
fn mix(k: u64) -> u64 {
    let mut x = k.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A key and its value.
pub type Item = (u64, u64);

/// The interface both dynamic hash indexes implement, so one test drives them.
pub trait DynHash {
    fn get(&self, k: u64) -> Option<u64>;
    fn insert(&mut self, k: u64, v: u64) -> Option<u64>;
    fn remove(&mut self, k: u64) -> Option<u64>;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Asserts the structural invariants; panics when one is broken.
    fn check(&self);
    /// Every stored entry, in no particular order.
    fn items(&self) -> Vec<Item>;
}
