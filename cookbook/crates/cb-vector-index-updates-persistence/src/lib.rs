//! RECIPE 873 (vectors): operating a vector index: deletes (tombstone vs graph repair vs rebuild), LSM segments, WAL, snapshots, crash recovery.
//! LEVEL: advanced
//! Use in: any vector store that must accept writes while serving queries and survive a crash (Lucene/Elasticsearch, Milvus, Weaviate, Qdrant, pgvector).   Run: cargo run --release -p cb-vector-index-updates-persistence
//!
//! WHY THIS IS HARD: proximity graphs are built for read-mostly data. A node cannot just be removed: its neighbours lose a route,
//! and the graph may fall apart. So production systems DO NOT edit big graphs in place; they combine four ideas, all built here:
//!   1. DELETES. (a) TOMBSTONE: mark the node dead, keep traversing THROUGH it (it is still a useful bridge), never return it.
//!      Recall holds, but the graph fills with ghosts and queries get slower (more hops per live result). (b) GRAPH REPAIR (FreshDiskANN
//!      style): for every in-neighbour w of the deleted node x, re-select w's links from nbrs(w) U nbrs(x) so w keeps a path to x's old
//!      neighbourhood, then unlink x. Costs a scan for in-neighbours (we scan; real systems keep reverse links or batch it).
//!      (c) REBUILD: build a fresh graph from the live vectors. Highest quality, highest price; done by compaction.
//!   2. UPDATE = DELETE + INSERT (an id has exactly one live copy; `loc` maps id -> memtable or segment generation).
//!   3. LSM-STYLE SEGMENTS (Lucene segments, Milvus growing/sealed segments): a small mutable MEMTABLE searched by brute force absorbs
//!      writes; when full it is sealed into an immutable SEGMENT with its own graph (flat scan below `flat_threshold` vectors,
//!      because a graph over 20 points is slower than scanning them). A query searches the memtable and every segment and merges
//!      the top-k lists. COMPACTION merges segments, drops dead vectors and REBUILDS the graph (quality restored, ghosts gone).
//!   4. DURABILITY. WAL: every acknowledged write is appended as [len][crc32][payload] BEFORE it is applied; recovery replays the WAL
//!      from the manifest's `wal_start`, stops at the first torn/corrupt record and TRUNCATES there (otherwise new appends would sit
//!      behind garbage). SEGMENT FILES: hand-written format `VSEG | version | dim | m | n | entry | ids | vectors | adjacency | crc32`;
//!      the parser rejects bad magic, unknown versions, truncation and any checksum mismatch. MANIFEST: the atomic commit point: list of live
//!      segment generations + their dead ids + `wal_start`; a segment file not named by the manifest is an ORPHAN from a crash and is deleted.
//!      "Disk" here is an in-memory struct of byte vectors (files, wal, manifest) so crashes can be injected at exact points.
//!   5. CONCURRENCY: readers clone an `Arc` snapshot of the segment list under a short read lock and search lock-free; compaction builds
//!      the merged segment OFF-LOCK from `Arc`s (prepare), then takes the write lock only to swap (commit), re-marking vectors that were
//!      deleted or updated in the meantime (epoch/RCU-style swap of immutable segments).
//!
//! VERIFIED: 1500 random operation sequences (put/upsert/delete/search/flush/compact + clean restart, torn WAL tail, crash after the
//! segment file was written but before the manifest, crash mid-compaction) against a HashMap oracle: no deleted id is ever returned, search is
//! EXACT for these tiny collections, every acknowledged put is findable after every restart; a large scenario measures recall drift after 40% deletes
//! and 10% updates, before and after compaction, and checks a restart reproduces identical results; serialised segments round-trip bit-exactly and every
//! sampled single-bit flip is detected; 4 reader threads x 5 passes against a writer that inserts, deletes and compacts.
//! HONEST RESULT (Part A): on this clustered data recall stays ~0.99+ under all three strategies; the drift you can see is COST: tombstoned
//! graphs need over 3x the distance computations at 80% deletes (570 vs 163-175 calls/query after repair or rebuild). Harder data (high intrinsic
//! dimension, small ef) shows recall loss too: try it via TRY NEXT.
//! COMMON USES: Lucene HNSW segments + live-docs bitsets + merge policy, Milvus growing/sealed segments + compaction, Weaviate HNSW tombstones + cleanup cycle,
//! Qdrant segments + WAL, FreshDiskANN (streaming inserts/deletes with consolidation), pgvector HNSW (VACUUM repairs graph links of dead tuples).
//! Read: FreshDiskANN: A Fast and Accurate Graph-Based ANN Index for Streaming Similarity Search, Singh et al. https://arxiv.org/abs/2105.09613 ;
//! https://arxiv.org/abs/1603.09320 (HNSW) ; https://lucene.apache.org/core/ (segments, `SegmentInfos`, live docs) ;
//! Database Internals (Petrov), ch. on LSM trees and WAL (cited by title).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: in `Graph::delete_repair` skip adding `nbrs(x)` to the candidates (only drop the edge). How much does recall at 60% deletes fall, and what happens to connectivity (count nodes unreachable from `entry`)?
//!   - [S] Add a `Store::get(id)` read path and a test that a vector deleted then re-put with the SAME id never resurrects its old value after a restart (which record in the WAL decides it?).
//!   - [M] Add a compaction policy `pick_segments(&self)` (merge only the smallest segments, size-tiered like Lucene's TieredMergePolicy) and measure write amplification (vectors rewritten per vector inserted) against merge-all.
//!   - [M] Break durability on purpose: remove the WAL truncate in `recover` and find the shortest operation sequence the model test needs to catch it; explain why in one comment.
//!   - [A] PROJECT: store each segment's vectors as int8 codes with f32 originals in a separate "file" (see `scalar_binary_quantization_rescoring`) and make compaction rebuild from codes; then add `Loc` bitmaps for a metadata filter like `filtered_ann_hybrid_search`.

#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was
#![allow(clippy::unusual_byte_groupings)] // the seeds read "recipe 873, part A": 0x873_A

// Read the modules bottom up, the way a write travels: util and format are the small tools; graph is the index and
// its file format; segment wraps a graph with its live-docs bits; disk holds the WAL and the manifest; store puts
// them together and recovers from a crash. The four parts of the old file are the checks, in checks/.
pub mod checks;
mod disk; // the simulated disk, the WAL records and the manifest
mod format; // CRC-32, FormatError, the checked byte reader
mod graph; // the proximity graph, three delete strategies, the segment file format
mod segment; // an immutable graph plus live-docs bits, and the Cfg knobs
mod store; // memtable + segments + loc, flush, two-phase compaction, recovery
mod util; // a seeded rng, l2, a total order on f32
