//! RECIPE 413 (database): column-store encodings, zone maps and vectorised scans over encoded data.
//! LEVEL: advanced
//! Use in: analytical (OLAP) engines, columnar file formats, time-series stores, anything scanning few columns of many rows.   Run: cargo run --release -p cb-columnar-encodings
//!
//! WHAT: a tiny column store. A column is cut into BLOCKS of 1024 values; every block is encoded independently with the
//! cheapest of six encodings and carries a ZONE MAP (min, max, null presence). Encodings (all exact, lossless for the full i64
//! range thanks to wrapping arithmetic and zigzag):
//! * PLAIN      8 bytes/value, the fallback when nothing else wins.
//! * RLE        (value, run length) pairs: wins on sorted or clustered low-cardinality data.
//! * DICT       sorted (order-preserving) dictionary + bit-packed codes. Because code order == value order, `lo <= v <= hi`
//!              becomes `clo <= code < chi`: the predicate is rewritten ONCE per block (two binary searches) and then evaluated
//!              on the packed codes without ever materialising a value. A first-appearance dictionary only supports equality.
//! * FOR        frame of reference: store `v - min` bit-packed; a predicate is shifted into offset space.
//! * DELTA      first value + zigzag-encoded differences, bit-packed: sorted ids, counters.
//! * DELTA2     delta of delta: timestamps with a steady tick have all-zero second differences, i.e. a width of 0 bits.
//! Bit packing uses a `BitWriter` that lets a value straddle two u64 words, so any width 0..=64 works.
//! NULLS live in a separate validity bitmap; null slots hold the previous value so they do not break runs or deltas, and the
//! scan ANDs the selection with the bitmap afterwards (SQL: NULL never satisfies a comparison).
//!
//! WHY: analytics touches few columns of many rows. Column layout reads only the bytes it needs, same-typed neighbours compress
//! far better than mixed rows, and queries can run on the compressed form: less memory traffic is the whole speedup.
//! A ZONE MAP lets a whole block be skipped (no match possible) or accepted wholesale (every row matches) from 16 bytes.
//!
//! HOW the scan works: `Segment::scan(lo, hi)` returns a SELECTION VECTOR (sorted row ids), the currency of vectorised engines:
//! the next operator (project, aggregate, join probe) consumes row ids instead of re-evaluating predicates. Per block:
//! skip / accept-all / scan-encoded-form. RLE filters per RUN (one comparison covers thousands of rows), DICT and FOR compare
//! packed integers, DELTA streams a running sum without allocating. A heuristic chooser computes one-pass statistics
//! (runs, distinct count, min/max, delta widths) and evaluates the exact size formula of each encoding; it never encodes
//! all six, and the test asserts its estimate equals the real encoded size.
//!
//! COMMON USES: Parquet/ORC-style files (dictionary, RLE/bit-packed hybrid, delta encodings, min/max statistics per page and row
//! group), ClickHouse and DuckDB column segments (zone maps / min-max indexes), Gorilla/Prometheus-style timestamp compression
//! (delta-of-delta), Vertica and C-Store projections sorted for RLE, late materialisation via selection vectors.
//! Read: C-Store (Stonebraker et al.) https://people.csail.mit.edu/tdanford/6830papers/stonebraker-cstore.pdf
//!       Parquet file format https://parquet.apache.org/docs/file-format/
//!       Roaring bitmaps (compressed selection sets) https://arxiv.org/abs/1402.6407
#![allow(clippy::doc_lazy_continuation, clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was

// Read the modules in this order: bitpack (zigzag and bit-packed arrays), encodings (the six encodings and scans on
// encoded data), chooser (statistics and exact size estimates) and segment (blocks, zone maps, null bitmaps and the
// segment scan). Each one uses only the modules before it.
mod bitpack; // zigzag, BitWriter, Packed
mod chooser; // one-pass statistics and the cheapest encoding
mod encodings; // PLAIN, RLE, DICT, FOR, DELTA, DELTA2: encode, decode, scan
mod segment; // blocks with zone maps and validity bitmaps, selection vectors

pub mod checks;
