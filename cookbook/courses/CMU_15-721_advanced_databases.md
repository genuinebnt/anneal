# CMU 15-721 Advanced Database Systems (topics from the Fall 2024 schedule)

Source: https://www.cs.cmu.edu/~15721-f24/schedule.html (Fall 2025 is taught by a different instructor; use its page for the latest reading list)

Coverage: 60 of 61 recipe slots exist.

| Lecture / topic | Recipes |
|---|---|
| Architecture of a Database System (Hellerstein, Stonebraker, Hamilton) | [`mini_kv_store`](../crates/cb-mini-kv-store/) ✅<br>[`tiny_sql_engine`](../crates/cb-tiny-sql-engine/) ✅<br>[`pg_wire_frontend`](../crates/cb-pg-wire-frontend/) ✅<br>[`toy_filesystem`](../crates/cb-toy-filesystem/) ✅ |
| Query optimization: Selinger / System R; extensible optimisers; join enumeration | [`query_optimizer`](../crates/cb-query-optimizer/) ✅<br>[`cascades_memo_optimizer`](../crates/cb-cascades-memo-optimizer/) ✅<br>[`join_enumeration_dpccp_dphyp`](../crates/cb-join-enumeration-dpccp-dphyp/) ✅ |
| Adaptive query processing: Eddies, sideways information passing, robust plans | [`adaptive_query_processing_eddies_sip`](../examples/database/adaptive_query_processing_eddies_sip.rs) ✅ |
| High-performance query processing: MonetDB/X100, compiled vs vectorized | [`volcano_vectorized_push`](../examples/database/volcano_vectorized_push.rs) ✅<br>[`vector_distance_kernels_simd`](../crates/cb-vector-distance-kernels-simd/) ✅<br>[`scan_kernels_runtime_filters`](../crates/cb-scan-kernels-runtime-filters/) ✅ |
| Joins: equi-join comparison, to-partition-or-not | [`join_algorithms`](../examples/database/join_algorithms.rs) ✅<br>[`radix_partitioned_hash_join`](../examples/database/radix_partitioned_hash_join.rs) ✅ |
| Parallel database systems (DeWitt/Gray) | [`parallel_query_morsel_exchange`](../crates/cb-parallel-query-morsel-exchange/) ✅ |
| Transaction management: granularity of locks, OCC, Hekaton, MVCC | [`lock_manager_deadlock`](../examples/database/lock_manager_deadlock.rs) ✅<br>[`timestamp_ordering_occ`](../examples/database/timestamp_ordering_occ.rs) ✅<br>[`mvcc_version_storage_gc`](../crates/cb-mvcc-version-storage-gc/) ✅ |
| Isolation levels: Adya, A Critique of ANSI SQL Isolation Levels | [`transaction_theory_serializability`](../examples/database/transaction_theory_serializability.rs) ✅<br>[`mvcc_snapshot_isolation`](../examples/database/mvcc_snapshot_isolation.rs) ✅<br>[`ssi_serializable_snapshot_isolation`](../crates/cb-ssi-serializable-snapshot-isolation/) ✅ |
| Commit protocols: consensus on transaction commit, R* | [`two_phase_commit`](../crates/cb-two-phase-commit/) ✅<br>[`paxos_basic_and_multi`](../crates/cb-paxos-basic-and-multi/) ✅ |
| Advanced access methods: R-trees, GiST, bitmap/variant indexes, BitWeaving, ByteSlice | [`spatial_search_structures`](../crates/cb-spatial-search-structures/) ✅<br>[`gist_generalized_search_tree`](../examples/data_structures/gist_generalized_search_tree.rs) ✅<br>[`hash_and_bitmap_indexes`](../crates/cb-hash-and-bitmap-indexes/) ✅<br>[`bitweaving_bit_sliced_scans`](../examples/database/bitweaving_bit_sliced_scans.rs) ✅ |
| Dremel: nested columnar storage | [`dremel_nested_columnar_shredding`](../examples/database/dremel_nested_columnar_shredding.rs) ✅<br>[`parquet_arrow_format`](../crates/cb-parquet-arrow-format/) ✅ |
| Snowflake: elastic data warehouse | [`cloud_warehouse_micro_partitions`](../examples/database/cloud_warehouse_micro_partitions.rs) ✅ |
| AI vector search in the database | [`ivf_flat`](../examples/search_vectors/ivf_flat.rs) ✅<br>[`hnsw_lite`](../examples/search_vectors/hnsw_lite.rs) ✅<br>[`product_quantization`](../examples/search_vectors/product_quantization.rs) ✅<br>[`mini_vector_database`](../crates/cb-mini-vector-database/) ✅ |
| Spanner: TrueTime and SQL | [`spanner_truetime_commit_wait`](../examples/distributed/spanner_truetime_commit_wait.rs) ✅<br>[`raft_membership_snapshots_multiraft`](../crates/cb-raft-membership-snapshots-multiraft/) ✅ |
| Lakehouse: Delta Lake, Spark RDDs | [`delta_lake_transaction_log`](../examples/database/delta_lake_transaction_log.rs) ✅ |
| Kafka: distributed log | [`kafka_log_model`](../crates/cb-kafka-log-model/) ✅<br>[`record_batch_codec`](../examples/distributed/record_batch_codec.rs) ✅ |
| Aurora and Neon: the log is the database | [`quorum_replication_dynamo`](../examples/distributed/quorum_replication_dynamo.rs) ✅<br>[`raft_membership_snapshots_multiraft`](../crates/cb-raft-membership-snapshots-multiraft/) ✅<br>[`disaggregated_log_storage`](../crates/cb-disaggregated-log-storage/) ✅ |
| Graph databases: Neo4j, Kuzu, worst-case optimal joins | [`property_graph_traversal`](../crates/cb-property-graph-traversal/) ✅<br>[`join_algorithms`](../examples/database/join_algorithms.rs) ✅<br>[`volcano_vectorized_push`](../examples/database/volcano_vectorized_push.rs) ✅ |
| Benchmarking databases: YCSB, TPC-H, coordinated omission | `perf_measure` 🔜<br>[`benchmark_harness_ycsb_tpch`](../crates/cb-benchmark-harness-ycsb-tpch/) ✅<br>[`tiny_sql_engine`](../crates/cb-tiny-sql-engine/) ✅ |
| Backup and recovery: torn pages, WAL archiving, PITR | [`aries_recovery`](../examples/database/aries_recovery.rs) ✅<br>[`full_page_writes_pitr`](../crates/cb-full-page-writes-pitr/) ✅<br>[`disaggregated_log_storage`](../crates/cb-disaggregated-log-storage/) ✅ |
| WiscKey and key-value separation | [`lsm_compaction_strategies`](../crates/cb-lsm-compaction-strategies/) ✅<br>[`wisckey_kv_separation`](../crates/cb-wisckey-kv-separation/) ✅<br>[`mini_kv_store`](../crates/cb-mini-kv-store/) ✅ |
| Calvin: deterministic transactions | [`calvin_deterministic_transactions`](../crates/cb-calvin-deterministic-transactions/) ✅ |
| Chain replication and CRAQ | [`chain_replication_craq`](../crates/cb-chain-replication-craq/) ✅ |
| Time-series tag index | [`timeseries_tag_index`](../crates/cb-timeseries-tag-index/) ✅ |
| Exactly-once streaming sinks | [`exactly_once_streaming_sinks`](../crates/cb-exactly-once-streaming-sinks/) ✅ |
| Optimizer calibration | [`optimizer_calibration`](../crates/cb-optimizer-calibration/) ✅ |
| DiskANN and the Vamana graph | [`diskann_vamana`](../crates/cb-diskann-vamana/) ✅ |
| Redshift: columnar MPP warehouse | [`columnar_encodings`](../crates/cb-columnar-encodings/) ✅<br>[`distributed_query_shuffle_broadcast_join`](../examples/database/distributed_query_shuffle_broadcast_join.rs) ✅ |

How to use: read the lecture's papers, attempt the recipe's asserts yourself (see ../HOW_TO_STUDY.md), then compare.
