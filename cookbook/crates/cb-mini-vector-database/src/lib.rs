//! CAPSTONE 877 (database): an embedded mini vector database: schema'd collections, WAL + memtable + immutable HNSW-lite segments, SQ8 with rescoring, filtered and hybrid search, snapshots, crash recovery, a text protocol.
//! LEVEL: capstone
//! Use in: understanding what a vector database adds on top of an ANN index; combines bytes and recovery, graph search, bitmaps, a parser, BM25, locks and model tests.   Run: cargo run --release -p cb-mini-vector-database
//!
//! WHAT: a vector index answers "nearest ids". A vector DATABASE also has to accept writes while serving reads, delete and update, survive a
//! crash, filter on metadata, mix keyword and vector relevance, and say what it is doing. This file does all of that in one process.
//!
//! LAYERS, bottom up:
//!   1. SCHEMA: a collection has a vector dimension, a metric (l2 | cosine | dot) and typed fields (keyword, int, bool, text). Every write is
//!      validated BEFORE it is logged, so the log never contains a record that cannot be applied. Cosine vectors are normalised once, on the
//!      way in, and `get` returns the normalised form. Every metric is turned into a DISTANCE (lower is better): squared L2, 1 - cos, -dot.
//!   2. WRITE PATH: validate -> append a [len][crc32][lsn, op] frame to the WAL -> apply to the MEMTABLE (exact, brute force). Returning Ok
//!      is the acknowledgement. A full memtable is FLUSHED into an immutable SEGMENT.
//!   3. SEGMENT (immutable, shared by Arc): ids, full-precision vectors, metadata, SQ8 codes, an inverted index from (field, value) to a
//!      bitmap, BM25 postings for text fields, and an HNSW-lite graph unless it is small (then a flat exact scan is cheaper and exact).
//!      The ONLY mutable per-segment state is a tombstone bitmap kept beside the Arc. Delete = set a bit. Update = delete + insert.
//!   4. COMPACTION is split in three so the slow part runs without any lock: PLAN (read lock: pick segments, clone Arcs and tombstones),
//!      BUILD (no lock: copy live rows, build a new graph), COMMIT (write lock: swap, and tombstone every row that was deleted or updated while
//!      we were building). A job whose inputs have meanwhile disappeared is rejected, never half-applied.
//!   5. DURABILITY: `checkpoint` writes a snapshot (every segment byte for byte, graphs included, plus the memtable and the last LSN) with an
//!      atomic replace, then truncates the WAL. Recovery loads the snapshot and replays WAL records with LSN > the snapshot's. A crash
//!      between those two steps is therefore harmless: old records are skipped by LSN. A TORN TAIL (the last frame is incomplete) is cut off;
//!      a complete frame with a bad checksum and more data AFTER it is corruption of acknowledged history and is reported, not discarded.
//!      LIMIT: a damaged LENGTH field can make mid-log corruption look like a torn tail; real logs add a checksum on the header and block
//!      framing. The "disk" is a struct of byte vectors so that crashes can be injected at exact points; there is no real fsync here.
//!   6. QUERIES: `Query` builder (top_k, filter, score threshold, ef, exact, text) and a filter language
//!      `genre = "jazz" and (year in 1990..1999 or not live = true) and label in ["a", "b"]`.
//!      Predicates are two-valued: a comparison on a missing field is false, so `not x = 1` INCLUDES rows without x (SQL would not).
//!      Each segment turns the filter into a bitmap and a PLANNER picks per segment:
//!        FLAT  no graph: exact scan of the matching rows.
//!        PRE   few matches: exact scan of just those rows.
//!        POST  most rows match: ordinary graph search with a widened ef, then drop non-matches.
//!        IN    otherwise: graph search that walks through every node but keeps only matches.
//!      Graph traversal scores SQ8 codes; the surviving `oversample * k` candidates are RESCORED with full-precision vectors. If a graph
//!      plan returns fewer than min(k, matches) rows, the segment falls back to PRE, so a filtered query is never silently short.
//!   7. HYBRID: BM25 over the text fields with GLOBAL statistics of the LIVE rows (all segments + memtable), so scores are comparable across
//!      segments and deletes do not skew IDF (Lucene, by contrast, keeps counting deleted docs until segments merge; that is cheaper:
//!      here every text query walks the postings of its terms and sums document lengths). The two ranked lists are fused by RECIPROCAL RANK
//!      FUSION: score = sum 1/(60 + rank).
//!   8. CONCURRENCY: one `RwLock` around the whole database state. Any number of readers search in parallel; writes are serialised by the
//!      write lock. Searches HOLD the read lock (simple, but a long search delays the writer; a production design publishes an immutable
//!      view through an Arc swap so readers never block writes). Compaction's expensive step holds nothing.
//!   9. INTERFACE: a tiny line protocol (CREATE, INSERT, SEARCH, ...) driven in process, with `+`, `-ERR` and `*n` replies as in RESP, and
//!      atomic METRICS counters.
//!
//! VERIFIED: bitmaps against BTreeSet; the filter printer and parser round-trip on 3000 random expressions, and malformed or over-deep input
//! gives an error; WAL cut at EVERY byte offset recovers exactly the acknowledged prefix; mid-log corruption is reported; a model test of 3000
//! random operations over three metrics (insert, upsert, delete, get, count, exact and approximate filtered search, BM25, flush, compaction
//! including writes that race a compaction job, checkpoint, restart, torn append, crash between snapshot and WAL truncation) against a
//! brute-force oracle: exact queries and BM25 match exactly, approximate queries never return a dead or non-matching row, are never short of
//! min(k, matches) when no score threshold is set, and keep mean recall above 0.95; a larger collection keeps recall@10 above a threshold per filter,
//! uses all four plans, and still does so after deletes, updates and compaction; snapshots round-trip bit-exactly and sampled bit flips are
//! rejected; 4 reader threads x 5 passes against a writer that updates, deletes and compacts; 3000 mangled protocol lines never panic; a
//! scripted session is printed and its replies checked.
//! LIMITS: single process, everything in RAM, no real files, no replication, no per-tenant limits, no query cancellation; recall figures are
//! for these small synthetic data sets only, and clustered data like this is easy (the large run stays at or near 1.0).
//! THE PLANNER IS A FIXED RULE (two thresholds), NOT A COST MODEL, and it is not optimal. Read the larger-collection table: after full
//! compaction the filter matching 261 of 4600 rows runs IN-filter and spends about ten times more distance calls than an exact scan of the
//! matches would (an SQ8 distance and a full one are not equally expensive, but the gap is large). `filtered_ann_hybrid_search` shows a
//! calibrated planner.
//!
//! COMMON USES: the same shape appears in Qdrant (segments, payload index, optimizer), Milvus (growing and sealed segments, compaction),
//! Weaviate (hybrid search with rank fusion), LanceDB, Elasticsearch/Lucene (immutable segments + live docs), pgvector (inherits WAL and
//! MVCC from Postgres).
//! Read: HNSW, Malkov and Yashunin https://arxiv.org/abs/1603.09320 ; SPANN https://arxiv.org/abs/2111.08566 ; RaBitQ
//! https://arxiv.org/abs/2405.12497 ; ann-benchmarks https://ann-benchmarks.com ; DiskANN, Subramanya et al.
//! https://proceedings.neurips.cc/paper/2019/file/09853c7fb1d3f8ee67a61b6bf4a7f8e6-Paper.pdf ; cited by title: Jegou, Douze and Schmid,
//! "Product Quantization for Nearest Neighbor Search"; Gollapudi et al., "Filtered-DiskANN"; Cormack, Clarke and Buettcher, "Reciprocal
//! Rank Fusion outperforms Condorcet and individual Rank Learning Methods" (SIGIR 2009).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: set `exact_scan_limit` to 0 and to 100000 in `large_collection`. Which filters change plan, and what happens
//!     to recall and to distance computations per query?
//!   - [S] Set `oversample` to 1. Which assertion fails first, and by how much does recall drop?
//!   - [M] Publish an immutable view (`Arc<View>`) that readers clone under a very short lock, so searches stop blocking writers. What must
//!     happen to the tombstone bitmaps?
//!   - [M] Add `DELETE ... WHERE expr` to the protocol. Decide how it is logged (the predicate, or the resolved ids?) and justify it.
//!   - [A] PROJECT: replace the simulated `Disk` with real files (write-temp, fsync, rename, fsync directory), add group commit, and run the
//!     crash tests by killing a child process.

#![allow(clippy::doc_overindented_list_items)] // the header above is the page's text, kept as it was

// Read the modules bottom up, the way the header lists the layers. error, util and bitmap are the small tools;
// schema and the filter language describe the data; codec, wal, sq8, graph and text are what a segment is made of;
// config, segment and collection hold the data; query and search read it; snapshot and db make it durable; protocol
// puts a text interface on top. The checks are in checks/.
mod bitmap; // a fixed-size set of row numbers
pub mod checks;
#[cfg(test)]
mod hostile_snapshot_tests; // snapshots that pass the checksum but have the wrong structure
mod codec; // the little-endian writer and the checked reader
mod collection; // memtable + segments + tombstones, and compaction in three steps
mod config; // the settings and the METRICS counters
mod db; // the RwLock'd database: write path, checkpoint, recovery, crash points
mod error; // DbError and Result
mod filter; // the filter tree: evaluate and print
mod filter_parser; // the filter lexer and parser
mod graph; // HNSW-lite
mod protocol; // the line protocol
mod query; // Query, QueryBuilder, Hit, reciprocal rank fusion
mod schema; // metric, field types, values, validation
mod search; // the per-segment planner, rescoring, BM25 and hybrid search
mod segment; // the immutable segment
mod snapshot; // the snapshot format
mod sq8; // one-byte codes for graph traversal
mod text; // tokenizer and BM25 terms
mod util; // a seeded rng and CRC-32
mod wal; // the write-ahead log

pub use config::Config;
pub use db::Db;
pub use error::DbError;
pub use protocol::execute;
pub use util::Rng;
