# Database internals: coverage matrix and build plan

Audit of 2026-12-11 (cookbook at `9ac5f0b3`). Goal from the owner: cover the database research landscape well enough to interview for
any database-internals role. Read with [COOKBOOK_CONTENT_PLAN](../plans/COOKBOOK_CONTENT_PLAN.md) and [ADVANCED_DB_COURSE](../ADVANCED_DB_COURSE.md).

## 1. State of what exists

- **No stubs.** Every database recipe is 530 to 4,300 lines; the 47 database-related crates (heap files, LRU-K, MVCC, LSM, optimizers,
  columnar, time series, vectors, Raft/Paxos/2PC and more) pass `cargo test --release`: **1,009 tests, 0 failed**. The 26 single-file
  examples in `examples/database/` were not run here (`./check.sh` does that).
- **Course maps are complete.** 15-445 49/49, 15-721 35/35, 15-799 22/22, time series 11/11, vectors 15/15. No 🔜 slot in any
  database map. (The 🔜 slots are in `CMU_systems_courses.md`, none database-specific except `bigtable_lite`, `ssd_ftl_simulator`.)
- **Two projects docs are briefs, not code.** `projects/03` (8 projects: walog, sstkit, lsmdb, pagedb, mvccdb, sqlmini, colfile,
  optjoin) and `06` (8 projects) are specs the owner builds; the recipes are the "read before" material. `pagedb` (disk B+tree with a
  buffer pool) has no finished reference: `bplus_tree` is in memory, `buffer_pool_clock` has no tree on top.
- **Stale items found:** `INDEX.md` linked `crates/cb-macros/README.md`, which did not exist (fixed in this PR).
- **Known unverified:** per `docs/ADVANCED_DB_COURSE.md`, vector and time-series reading lists are not CMU-official; sources must be
  verified before linking (course standard: never invent a paper or URL).

## 2. Coverage matrix

Strong = recipe with differential or oracle tests. Thin = covered inside a larger recipe only.

| Area | What exists | Gap | Priority |
|---|---|---|---|
| Heap/page storage | slotted pages, heap file, NSM/DSM/PAX | TOAST/overflow pages, free-space map, vacuum/HOT (Postgres) | P2 |
| B-tree family | in-memory B+tree, bulk load, OLC B-tree, Bw-tree, ART, B-epsilon, skiplist | **on-disk B+tree on the buffer pool**; copy-on-write B-tree (LMDB/redb); concurrent crabbing on disk pages | **P1** |
| LSM | mini-kv, compaction strategies | leveled LSM with MANIFEST + snapshots, key-value separation (WiscKey), object-store LSM (SlateDB) | P2 |
| Buffer mgmt | clock, LRU-K, cache zoo, vmcache/LeanStore | direct I/O + io_uring storage backend (model exists, no engine) | P2 |
| Indexing | hash, bitmap, roaring, cracking, GiST, spatial, learned, FM-index | inverted/posting-list compression beyond search engine (PForDelta), extendible hashing on disk | P3 |
| Concurrency control | serializability theory, 2PL + deadlock, T/O + OCC, MVCC SI, version GC | **SSI** (Cahill/Postgres) as its own recipe, predicate/range locks, Silo/epoch OCC, Hekaton, Jepsen-style anomaly checker (Elle) | **P1** |
| Recovery | WAL, ARIES, group commit | torn-page/full-page writes, physiological logging, PITR and base backups | P2 |
| Parsing and binding | tiny SQL engine, Pratt parser, window functions | Postgres wire protocol front end (planned in ADVANCED_DB_COURSE), prepared statements | P2 |
| Optimization | System R, Cascades, DPccp/DPhyp, rewrite + magic sets, unnesting, cardinality lab, plan cache, parametric, adaptive | physical properties/interesting orders in depth, cost-model calibration against a real executor, optimizer testing at scale | P3 |
| Execution | Volcano/vectorized/push, morsels, codegen, joins, radix hash join, WCOJ, external sort | SIMD selection/filter kernels on columns, late materialization, hash-aggregation spill with real I/O, runtime filters (bloom pushdown) | P2 |
| OLAP/columnar | encodings, Dremel, bit-weaving, zone maps, micro-partitions, Delta log | **Parquet/Arrow format reader-writer**, Iceberg-style manifests, string compression (FSST), vectorized decompression | **P1** |
| Distributed txn and consensus | Raft, Paxos, 2PC, percolator/HLC, Spanner TrueTime, sagas | **Raft membership change and snapshots**, deterministic txns (Calvin), 3PC and recovery of 2PC, Multi-Paxos leader leases | **P1** |
| Sharding/replication | consistent + hash partitioning, Dynamo quorums, CDC log, shuffle joins | **range sharding with splits/rebalancing (multi-Raft, TiKV/Cockroach)**, chain replication, streaming WAL shipping/logical replication end to end | **P1** |
| Cloud-native | warehouse micro-partitions, Delta, Kafka log | Aurora "log is the database", Neon safekeeper/pageserver, disaggregated buffer pool, caching tiers over object storage | P2 |
| Time series | TSM, Gorilla, hypertables, sketches, ASOF | tag/inverted series index with high cardinality, retention policy engine | P3 |
| Vector/search | brute force, IVF, PQ, HNSW, Vamana, SPANN, filtered, hybrid, eval, mini DB | DiskANN beyond lite, RaBitQ/binary quant limits, GPU/CAGRA overview (reading) | P3 |
| Graph | WCOJ, CSR graph (algorithms) | **property-graph store and traversal engine** (adjacency lists, Cypher-style pattern match, GQL), Pregel/BSP | P2 |
| Streaming | windows/watermarks, Chandy-Lamport, DBSP IVM | exactly-once sinks/checkpoint barriers, Materialize-style arrangements | P3 |
| Testing/verification | sqllogictest, TLP/NoREC, DST, linearizability checker, model checker | **crash-consistency tester for a storage engine (fault-injecting FS)**, TLA+ specs of Raft/2PC shipped with the recipes, Elle-style isolation checker | **P1** |
| Performance engineering | perf chapter, SIMD, cache locality | YCSB/TPC-H/TPC-C style benchmark harness over your engine, flame-graph reading, tail-latency methodology | P2 |
| Codebase reading | SYSTEMS_READING lists Postgres docs-level, mini-lsm, redb, sled | **a guided read of Postgres, RocksDB, DuckDB, TiKV, SQLite source (entry files, call path for one query/write)** | **P1** |
| Interview prep | CMU course maps, katas in projects 3 and 6 | a question bank per area (design a buffer pool, why does MVCC need GC, ARIES redo/undo walk-through), mock design prompts | **P1** |

## 3. Gaps against the CMU lists

None by topic: every lecture row has a recipe. Gaps are depth, not breadth:

1. 15-445 projects (buffer pool, B+tree index, executors, MVCC) are covered by in-memory recipes; no recipe composes them on disk.
   This is the single largest gap against how the course is actually assessed (BusTub in Rust lives in `courses/bustub`).
2. 15-445 has no recipe for SSI, predicate locks or crash-consistency testing, and 15-721 has no Parquet/Arrow or Iceberg recipe.
3. 15-721 industry lectures (Photon, DuckDB, Velox, Snowflake internals) are covered by concept recipes, not reading guides.

## 4. Prioritised build plan (proposal, nothing built yet)

P1, in this order (each is a crate with oracle tests, one commit per module):

1. ✅ built, `cookbook/crates/cb-disk-btree-on-buffer-pool`: `disk_btree_on_buffer_pool`: B+tree over pages with a pin/unpin buffer pool, split/merge, crabbing, crash-safe via WAL.
   Why: the classic interview topic, and closes the pagedb gap.
2. ✅ built, `cookbook/crates/cb-ssi-serializable-snapshot-isolation`: `ssi_serializable_snapshot_isolation` (+ Elle-style anomaly checker). Why: Postgres/CockroachDB isolation is asked in every
   transactions interview; ties MVCC to serializability.
3. ✅ built, `cookbook/crates/cb-crash-consistency-fault-fs` (found three real bugs, fixed): `crash_consistency_fault_fs`: fault-injecting filesystem and a crash tester run against the LSM and WAL recipes. Why: how real
   storage teams find bugs; reuses existing crates.
4. ✅ built, `cookbook/crates/cb-parquet-arrow-format`. `parquet_arrow_format`: a Parquet-like file (row groups, pages, dictionary, statistics, predicate pushdown) and Arrow buffers.
   Why: the OLAP lingua franca; DuckDB/Spark/Photon roles.
5. ✅ built, `cookbook/crates/cb-raft-membership-snapshots-multiraft`. `raft_membership_snapshots_multiraft`: joint consensus, log compaction, snapshots, range split over Raft groups. Why: TiKV,
   CockroachDB and every distributed-SQL role.
6. ✅ written (UNVERIFIED, see the file's banner; run tools/check-source-guides.py), docs/cookbook/SOURCE_READING_GUIDES.md. `database_codebase_reading_guides`: Postgres, RocksDB, DuckDB, SQLite, TiKV, one write and one query traced through each. Why:
   interviews ask "have you read X"; guides must cite files verified on the real repos.
7. ⏭ skipped by the owner (not code). `interview_question_bank`: per area, with model answers pointing at the recipes.

P2 (built so far: ✅ copy-on-write B-tree `cb-cow-btree`, ✅ Postgres vacuum/TOAST/HOT `cb-heap-vacuum-toast-hot`, ✅ Postgres wire front end `cb-pg-wire-frontend`, ✅ SIMD scan kernels and runtime filters `cb-scan-kernels-runtime-filters`, ✅ disaggregated log storage `cb-disaggregated-log-storage`, ✅ property-graph traversal engine `cb-property-graph-traversal`, ✅ benchmark harness YCSB and TPC-H-like `cb-benchmark-harness-ycsb-tpch`, ✅ full-page writes and PITR `cb-full-page-writes-pitr`, ✅ WiscKey `cb-wisckey-kv-separation`): copy-on-write B-tree (LMDB/redb), Postgres vacuum/TOAST/HOT, Postgres wire front end, SIMD scan kernels and runtime filters,
Aurora/Neon disaggregated log, property-graph traversal engine, benchmark harness (YCSB, TPC-H subset), full-page writes and PITR,
WiscKey.
P3 (built so far: ✅ Calvin `cb-calvin-deterministic-transactions`, ✅ chain replication and CRAQ `cb-chain-replication-craq`, ✅ time-series tag index `cb-timeseries-tag-index`, ✅ exactly-once streaming sinks `cb-exactly-once-streaming-sinks`, ✅ optimizer calibration `cb-optimizer-calibration`, ✅ DiskANN depth `cb-diskann-vamana`): Calvin, chain replication, tag index for time series, exactly-once streaming sinks, optimizer calibration, DiskANN depth.

Rules when building: follow `docs/cookbook/SPLIT_GUIDE.md`, verify every paper and URL before linking, regenerate maps with
`python3 courses.py` and `index.py`, run `./check.sh` for the new crates.
