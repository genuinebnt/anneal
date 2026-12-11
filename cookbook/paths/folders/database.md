# Chapter `database`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`asof_joins_gap_filling`](../../crates/cb-asof-joins-gap-filling/) | intermediate | time-series joins and alignment: ASOF/window/interval joins, resampling and gap filling, ordering and duplicate policies, DST-safe integer time math. |
| 2 | [`consistent_snapshots_sql_logic_tests`](../../crates/cb-consistent-snapshots-sql-logic-tests/) | intermediate | how database engines are tested: sqllogictest scripts, differential testing, TLP and NoREC, test-case reduction, coverage-guided fuzzing. |
| 3 | [`database_cracking_zone_maps_imprints`](../../examples/database/database_cracking_zone_maps_imprints.rs) | intermediate | lightweight adaptive indexing: zone maps, column imprints and database cracking. |
| 4 | [`evidence_log`](../../examples/database/evidence_log.rs) | intermediate | keeping the evidence behind each answer: observations, coverage, corrections and as-of questions. |
| 5 | [`record_matching`](../../examples/database/record_matching.rs) | intermediate | matching records from several sources that describe the same thing. |
| 6 | [`relational_algebra_engine`](../../crates/cb-relational-algebra-engine/) | intermediate | relational model and algebra: bags vs sets, operators, a typed expression evaluator, equivalence rewrites. |
| 7 | [`adaptive_feedback_reoptimization`](../../examples/database/adaptive_feedback_reoptimization.rs) | advanced | learning from execution: LEO-style feedback repository, mid-query re-optimization with checkpoints, plan stitching. |
| 8 | [`adaptive_query_processing_eddies_sip`](../../examples/database/adaptive_query_processing_eddies_sip.rs) | advanced | adaptive query processing at runtime: eddies, runtime filters (sideways information passing), join switching, skew re-partitioning, look-ahead information passing. |
| 9 | [`aries_recovery`](../../examples/database/aries_recovery.rs) | advanced | ARIES crash recovery: WAL with LSNs and CLRs, steal/no-force buffer pool, fuzzy checkpoints, analysis/redo/undo. |
| 10 | [`benchmark_harness_ycsb_tpch`](../../crates/cb-benchmark-harness-ycsb-tpch/) | advanced | database benchmarks, YCSB and TPC-H, built so that the numbers mean something. |
| 11 | [`bitweaving_bit_sliced_scans`](../../examples/database/bitweaving_bit_sliced_scans.rs) | advanced | bit-parallel scans over compressed codes: BitWeaving/V, BitWeaving/H and ByteSlice. |
| 12 | [`buffer_management_vmcache_swizzling`](../../crates/cb-buffer-management-vmcache-swizzling/) | advanced | modern buffer management: pointer swizzling + cooling FIFO (LeanStore), page-state words + optimistic latches (vmcache) |
| 13 | [`buffer_pool_clock`](../../examples/database/buffer_pool_clock.rs) | advanced | a buffer pool: page frames, pin counts with an RAII guard, dirty write-back, CLOCK / LRU / LRU-2. |
| 14 | [`calvin_deterministic_transactions`](../../crates/cb-calvin-deterministic-transactions/) | advanced | Calvin, deterministic transactions without two-phase commit. |
| 15 | [`cardinality_estimation_lab`](../../crates/cb-cardinality-estimation-lab/) | advanced | cardinality estimation lab: independence, histogram-join, wander-join sampling, Fast-AGMS sketches and a learned regressor on an IMDB-like schema. |
| 16 | [`cascades_memo_optimizer`](../../crates/cb-cascades-memo-optimizer/) | advanced | a Cascades-style top-down optimiser: memo of groups, transformation + implementation rules, enforcers, branch-and-bound. |
| 17 | [`cdc_logical_replication_log`](../../examples/database/cdc_logical_replication_log.rs) | advanced | change data capture and logical replication: WAL decoding in commit order, replication slots, snapshot+stream bootstrap, idempotent sink |
| 18 | [`chain_replication_craq`](../../crates/cb-chain-replication-craq/) | advanced | chain replication and CRAQ, strongly consistent replication with reads from every replica. |
| 19 | [`cloud_warehouse_micro_partitions`](../../examples/database/cloud_warehouse_micro_partitions.rs) | advanced | cloud data warehouse core ideas: micro-partitions, pruning metadata, clustering, time travel, zero-copy clone, elastic compute. |
| 20 | [`columnar_encodings`](../../crates/cb-columnar-encodings/) | advanced | column-store encodings, zone maps and vectorised scans over encoded data. |
| 21 | [`cow_btree`](../../crates/cb-cow-btree/) | advanced | a copy-on-write B+tree (the LMDB and redb design). |
| 22 | [`crash_consistency_fault_fs`](../../crates/cb-crash-consistency-fault-fs/) | advanced | a crash-consistency tester (ALICE style): syscall traces to every legal post-crash disk state, with recovery checked on each. |
| 23 | [`datalog_engine_semi_naive`](../../crates/cb-datalog-engine-semi-naive/) | advanced | a Datalog engine: parser, safety checks, stratified negation/aggregation, naive vs semi-naive, indexes, magic sets. |
| 24 | [`delta_lake_transaction_log`](../../examples/database/delta_lake_transaction_log.rs) | advanced | Delta Lake style table format: a transaction log over an object store with optimistic concurrency. |
| 25 | [`disaggregated_log_storage`](../../crates/cb-disaggregated-log-storage/) | advanced | the log is the database, disaggregated log storage as in Aurora and Neon. |
| 26 | [`disk_btree_on_buffer_pool`](../../crates/cb-disk-btree-on-buffer-pool/) | advanced | an on-disk B+tree over a pin/unpin buffer pool: page layout, splits and merges, latch crabbing, range iterators, redo WAL. |
| 27 | [`diskann_vamana`](../../crates/cb-diskann-vamana/) | advanced | DiskANN in depth, the Vamana graph and the disk index built on it. |
| 28 | [`distributed_query_shuffle_broadcast_join`](../../examples/database/distributed_query_shuffle_broadcast_join.rs) | advanced | distributed query processing: partitioning, pruning, two-phase aggregation, co-located/broadcast/shuffle/Bloom joins, skew, sample sort. |
| 29 | [`dremel_nested_columnar_shredding`](../../examples/database/dremel_nested_columnar_shredding.rs) | advanced | Dremel/Parquet nested record shredding: repetition and definition levels, the assembly FSM, level encoding. |
| 30 | [`exactly_once_streaming_sinks`](../../crates/cb-exactly-once-streaming-sinks/) | advanced | exactly-once stream processing and its sinks. |
| 31 | [`external_sort_hash_aggregation`](../../examples/database/external_sort_hash_aggregation.rs) | advanced | external merge sort, top-N, and hash aggregation that spills (partition, recurse on skew), with IO counted in pages. |
| 32 | [`full_page_writes_pitr`](../../crates/cb-full-page-writes-pitr/) | advanced | full-page writes, the doublewrite buffer, crash recovery and point-in-time recovery. |
| 33 | [`hash_and_bitmap_indexes`](../../crates/cb-hash-and-bitmap-indexes/) | advanced | hash indexes (extendible, linear) and compressed bitmap indexes (equality/range encoded, WAH-style). |
| 34 | [`heap_vacuum_toast_hot`](../../crates/cb-heap-vacuum-toast-hot/) | advanced | the PostgreSQL heap: MVCC tuple versions, HOT updates, pruning, VACUUM and TOAST. |
| 35 | [`hybrid_logical_clock_snapshots_percolator`](../../crates/cb-hybrid-logical-clock-snapshots-percolator/) | advanced | transactions without a classic 2PC coordinator: PERCOLATOR (client-driven snapshot isolation) and CALVIN (deterministic ordering) |
| 36 | [`hypertables_continuous_aggregates`](../../crates/cb-hypertables-continuous-aggregates/) | advanced | TimescaleDB-style hypertables: time/space chunking, chunk exclusion, columnar chunk compression, retention, continuous aggregates, gapfill. |
| 37 | [`incremental_view_maintenance_dbsp`](../../examples/database/incremental_view_maintenance_dbsp.rs) | advanced | incremental view maintenance with z-sets and DBSP: I, D, z^-1, bilinear join, distinct, aggregates, recursion. |
| 38 | [`join_algorithms`](../../examples/database/join_algorithms.rs) | advanced | join algorithms compared: nested loop, block NL, index NL, hash, GRACE hash, sort-merge, outer/semi/anti, Bloom. |
| 39 | [`join_enumeration_dpccp_dphyp`](../../crates/cb-join-enumeration-dpccp-dphyp/) | advanced | join enumeration: DPsize, DPsub, DPccp, DPhyp, top-down partitioning, and GOO/IDP/linearised heuristics for huge queries |
| 40 | [`leapfrog_triejoin_worst_case_optimal`](../../examples/database/leapfrog_triejoin_worst_case_optimal.rs) | advanced | worst-case optimal joins: AGM bound, Generic Join and Leapfrog Triejoin vs binary hash-join plans. |
| 41 | [`lock_manager_deadlock`](../../examples/database/lock_manager_deadlock.rs) | advanced | a lock manager: multi-granularity intention locks, FIFO queues, upgrades, deadlock detection and prevention. |
| 42 | [`logging_schemes_group_commit`](../../crates/cb-logging-schemes-group-commit/) | advanced | Write-ahead logging schemes (physical, logical, physiological), group commit, async commit, log ring buffer, checkpoints. |
| 43 | [`lru_k_replacer_disk_scheduler`](../../crates/cb-lru-k-replacer-disk-scheduler/) | advanced | LRU-K replacer, a background disk scheduler with futures, and a concurrent buffer pool with page guards. |
| 44 | [`lsm_compaction_strategies`](../../crates/cb-lsm-compaction-strategies/) | advanced | LSM compaction strategies (leveled, size-tiered, lazy leveling, FIFO) with exact amplification accounting and Monkey-style bloom filters. |
| 45 | [`mvcc_snapshot_isolation`](../../examples/database/mvcc_snapshot_isolation.rs) | advanced | MVCC snapshot isolation: version chains, first-committer-wins, GC, write skew, and SSI. |
| 46 | [`mvcc_version_storage_gc`](../../crates/cb-mvcc-version-storage-gc/) | advanced | MVCC implementation choices: version storage (append-only O2N/N2O, time-travel, delta), garbage collection, index pointers. |
| 47 | [`online_schema_change`](../../examples/database/online_schema_change.rs) | advanced | online schema change without locking: shadow-table copy + change log (gh-ost style), expand/contract with batched backfill |
| 48 | [`optimizer_calibration`](../../crates/cb-optimizer-calibration/) | advanced | optimizer calibration, fitting a cost model to the machine and the data. |
| 49 | [`parallel_query_morsel_exchange`](../../crates/cb-parallel-query-morsel-exchange/) | advanced | parallel query execution: morsel-driven pipelines, exchange operators, parallel build/probe, sample sort. |
| 50 | [`parametric_query_optimization`](../../examples/database/parametric_query_optimization.rs) | advanced | parametric query optimization: plan diagrams, anorexic reduction, robust plans, bouquets, generic vs custom plans. |
| 51 | [`parquet_arrow_format`](../../crates/cb-parquet-arrow-format/) | advanced | the Parquet file format from the bytes up, plus Arrow-style columnar arrays: row groups, pages, dictionary and RLE encodings, statistics, pushdown. |
| 52 | [`pg_wire_frontend`](../../crates/cb-pg-wire-frontend/) | advanced | the PostgreSQL wire protocol, as a server in front of a SQL engine. |
| 53 | [`plan_cache_multiplan_trial`](../../crates/cb-plan-cache-multiplan-trial/) | advanced | plan cache, plan baselines, MongoDB-style multi-plan trial, UDF optimisation and hints. |
| 54 | [`property_graph_traversal`](../../crates/cb-property-graph-traversal/) | advanced | a property-graph traversal engine, as in Neo4j, Kuzu, and the graph layers of TigerGraph and Memgraph. |
| 55 | [`query_compilation_data_centric_codegen`](../../crates/cb-query-compilation-data-centric-codegen/) | advanced | query compilation: data-centric produce/consume codegen (closures, register bytecode, Rust source) vs Volcano and vectorized |
| 56 | [`query_rewrite_rules_magic_sets`](../../crates/cb-query-rewrite-rules-magic-sets/) | advanced | query rewrite rules over a Query Graph Model (view merging, pushdown, join/DISTINCT elimination, outer-join simplification, unnesting) and magic sets |
| 57 | [`radix_partitioned_hash_join`](../../examples/database/radix_partitioned_hash_join.rs) | advanced | in-memory hash joins: no-partition join vs radix-partitioned join vs sort-merge. |
| 58 | [`raft_membership_snapshots_multiraft`](../../crates/cb-raft-membership-snapshots-multiraft/) | advanced | Raft membership changes, snapshots and multi-Raft range sharding. |
| 59 | [`scan_kernels_runtime_filters`](../../crates/cb-scan-kernels-runtime-filters/) | advanced | column-scan kernels and join runtime filters. |
| 60 | [`slotted_pages_heap_file`](../../crates/cb-slotted-pages-heap-file/) | advanced | slotted pages and a heap file: variable-length tuples, stable record ids, compaction, forwarding, overflow pages. |
| 61 | [`sql_window_functions_ctes`](../../crates/cb-sql-window-functions-ctes/) | advanced | modern SQL over in-memory tables: window functions, CTEs, recursive CTEs, LATERAL, GROUPING SETS. |
| 62 | [`ssi_serializable_snapshot_isolation`](../../crates/cb-ssi-serializable-snapshot-isolation/) | advanced | serializable snapshot isolation (SSI) and an Elle-style isolation anomaly checker. |
| 63 | [`statistics_histograms_sketches`](../../examples/database/statistics_histograms_sketches.rs) | advanced | optimizer statistics: histograms (equi-width, equi-depth, V-optimal, MaxDiff), MCV lists, NDV sketches, sampling, multi-column stats. |
| 64 | [`storage_models_nsm_dsm_pax`](../../crates/cb-storage-models-nsm-dsm-pax/) | advanced | storage models: row store (NSM), column store (DSM) and PAX, with an IO and cache-line cost meter. |
| 65 | [`subquery_unnesting_decorrelation`](../../crates/cb-subquery-unnesting-decorrelation/) | advanced | subquery unnesting and decorrelation with dependent joins (correlated scalar/EXISTS/IN/ANY/ALL/LATERAL -> joins). |
| 66 | [`succinct_wavelet_fm_index`](../../examples/database/succinct_wavelet_fm_index.rs) | advanced | succinct data structures: rank/select bitvector, wavelet matrix, BWT, FM-index, Elias-Fano. |
| 67 | [`timeseries_sketches_downsampling_anomaly`](../../crates/cb-timeseries-sketches-downsampling-anomaly/) | advanced | analytics on sample streams: LTTB / min-max downsampling, DDSketch and t-digest quantiles, irregular EWMA, Holt-Winters, anomaly detectors, change points, forecasting. |
| 68 | [`timeseries_tag_index`](../../crates/cb-timeseries-tag-index/) | advanced | the tag index of a time-series database. |
| 69 | [`timestamp_ordering_occ`](../../examples/database/timestamp_ordering_occ.rs) | advanced | Non-locking concurrency control: basic timestamp ordering, the Thomas write rule, optimistic CC (Kung-Robinson), and strict 2PL wait-die for comparison. |
| 70 | [`transaction_theory_serializability`](../../examples/database/transaction_theory_serializability.rs) | advanced | Transaction theory: schedules, conflict/view serializability, recoverability classes, ACID, and Adya's isolation phenomena. |
| 71 | [`tsm_time_series_engine`](../../crates/cb-tsm-time-series-engine/) | advanced | a TSM/Prometheus-TSDB-style time-series engine: tag index with postings, WAL + head, immutable blocks, compaction, retention, tombstones, downsampling queries. |
| 72 | [`volcano_vectorized_push`](../../examples/database/volcano_vectorized_push.rs) | advanced | one query, four execution models: Volcano, vectorized, push/data-centric, fused loop. |
| 73 | [`wisckey_kv_separation`](../../crates/cb-wisckey-kv-separation/) | advanced | WiscKey, key-value separation in a log-structured merge tree. |
