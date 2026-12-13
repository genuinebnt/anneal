//! RECIPE 702 (database): storage models: row store (NSM), column store (DSM) and PAX, with an IO and cache-line cost meter.
//! LEVEL: advanced
//! Use in: choosing a physical layout for OLTP vs OLAP tables; understanding why column stores scan fast.   Run: cargo run --release -p cb-storage-models-nsm-dsm-pax
//! COMMON USES: NSM is the layout of PostgreSQL, MySQL/InnoDB and SQLite tables (OLTP); DSM is the layout of column stores
//! such as ClickHouse, DuckDB's storage, Vertica and Parquet/ORC files; PAX (minipages per column inside each page) is what
//! Parquet row groups and several hybrid engines (and the original PAX paper's research systems) do to keep one page per
//! row group while getting columnar cache behaviour.
//! Course: CMU 15-445 Intro to Database Systems, Lecture 06 (Storage Models and Compression: NSM, DSM, PAX).

//!
//! WHAT: one table (`id u64, qty u32, price i64, cat` short low-cardinality string, `name` variable string), three physical
//! layouts, all built from real 4 KiB byte pages and accessed only through a `Meter` that records every byte range read:
//! distinct PAGES touched (the IO cost), distinct 64-byte CACHE LINES touched (the memory-bandwidth/CPU cost) and bytes read.
//! * NSM (row store): a slotted page of whole rows. Reading one full tuple touches one page and about one cache line; scanning
//!   one column still drags every row's other columns through the cache.
//! * DSM (column store): one file of pages per column, fixed-width values packed densely, strings in slotted column pages.
//!   Row i is value i of every column (RECORD ID ALIGNMENT), so rebuilding a tuple touches one page per column (5 here) and
//!   a column aggregate touches only that column's pages.
//! * PAX: pages hold the same rows as NSM would, but inside the page each column has its own MINIPAGE. IO is as cheap as NSM
//!   (one page per tuple), the cache behaviour of a column scan is as good as DSM, but a scan still reads every page of the
//!   table. Optionally the low-cardinality `cat` minipage is DICTIONARY ENCODED (per-page dictionary + 1-byte codes): more
//!   rows per page and an equality filter can first look the constant up in the dictionary (absent: skip the page's codes) and
//!   then compare one-byte codes.
//! Late vs early MATERIALISATION: filter on one column, collect matching row ids, and only then fetch the other columns for
//! the survivors (late) versus rebuilding every tuple first and filtering afterwards (early).
//!
//! VERIFIED: all four layouts (NSM, DSM, PAX, PAX+dictionary) answer 500 random queries (point reads, column projections of
//! random rows, column sums, filter-then-aggregate, wide scans, string equality) identically to a plain `Vec<Row>` oracle.
//! The meter then asserts the textbook winners: NSM wins full-tuple point reads (1 page vs 5 for DSM), DSM and PAX win
//! single-column scans in cache lines (and DSM wins in pages), PAX does not win in pages, dictionary PAX shrinks the file,
//! and late materialisation touches less than early.
//!
//! Read: https://15445.courses.cs.cmu.edu/fall2024/slides/05-storage3.pdf (CMU 15-445 storage models lecture),
//! https://www.pdl.cmu.edu/PDL-FTP/Database/pax.pdf (Ailamaki et al., "Weaving Relations for Cache Performance", VLDB 2001) and
//! https://db.cs.cmu.edu/papers/2022/cidr2022-p13-crotty.pdf (Crotty et al., "Are You Sure You Want to Use MMAP in Your DBMS", background on page IO)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules bottom up: row (the table's values and their byte images), meter (every read of table bytes goes
// through it), layout (the trait all three layouts implement, and the slotted page two of them use), then the layouts
// themselves: nsm (rows), dsm (columns) and pax (columns inside each page). The checks, the seeded data, the queries
// and the oracle live in `checks/`.
mod dsm; // the column store: one file of pages per column
mod layout; // the Layout trait, predicates, and the slotted page NSM and DSM share
mod meter; // the cost meter: distinct pages, distinct cache lines, bytes
mod nsm; // the row store: slotted pages of whole rows
mod pax; // PAX: one page per group of rows, a minipage per column, optional dictionary
mod row; // the table's rows and values, and their byte images

pub mod checks;

pub use dsm::Dsm;
pub use layout::{Layout, Pred};
pub use meter::Meter;
pub use nsm::Nsm;
pub use pax::Pax;
pub use row::{Row, Val};

/// Bytes in a page.
pub const PAGE: usize = 4096;
/// Bytes in a cache line.
pub const LINE: usize = 64;
/// Columns in the table: id, qty, price, cat, name.
pub const NCOLS: usize = 5;
/// Byte widths of the three fixed-width columns (id, qty, price).
const WIDTH: [usize; 3] = [8, 4, 8];
/// The values of the low-cardinality `cat` column.
const CATS: [&str; 8] = [
    "books",
    "games",
    "toys",
    "garden",
    "electronics",
    "grocery",
    "pets",
    "office",
];

/// The seeded xorshift generator for the rows and the queries.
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
}
