# CMU 15-445/645 Intro to Database Systems (Fall 2025 schedule)

Source: https://15445.courses.cs.cmu.edu/fall2025/schedule.html (lecture list read from the course site on 2026-11-25)

Coverage: 57 of 57 recipe slots exist.

| Lecture / topic | Recipes |
|---|---|
| 01 Relational Model & Algebra | [`relational_algebra_engine`](../crates/cb-relational-algebra-engine/) ✅ |
| 02 Modern SQL (window functions, CTEs) | [`tiny_sql_engine`](../crates/cb-tiny-sql-engine/) ✅<br>[`sql_window_functions_ctes`](../crates/cb-sql-window-functions-ctes/) ✅ |
| 03 Database Storage I (pages, heap files) | [`slotted_pages_heap_file`](../crates/cb-slotted-pages-heap-file/) ✅ |
| 04 Memory Management (buffer pool; replacement policies: LRU, CLOCK, LRU-K, 2Q, ARC, SIEVE) | [`buffer_pool_clock`](../examples/database/buffer_pool_clock.rs) ✅<br>[`cache_policy_zoo`](../examples/data_structures/cache_policy_zoo.rs) ✅<br>[`lru_k_replacer_disk_scheduler`](../crates/cb-lru-k-replacer-disk-scheduler/) ✅ |
| 05 Database Storage II (log-structured, tuple layout) | [`mini_kv_store`](../crates/cb-mini-kv-store/) ✅<br>[`lsm_compaction_strategies`](../crates/cb-lsm-compaction-strategies/) ✅ |
| 06 Storage Models & Compression | [`columnar_encodings`](../crates/cb-columnar-encodings/) ✅<br>[`storage_models_nsm_dsm_pax`](../crates/cb-storage-models-nsm-dsm-pax/) ✅<br>[`parquet_arrow_format`](../crates/cb-parquet-arrow-format/) ✅ |
| 07 Hash Tables | [`open_addressing_map`](../examples/data_structures/open_addressing_map.rs) ✅<br>[`cuckoo_hashing`](../examples/data_structures/cuckoo_hashing.rs) ✅<br>[`hash_and_bitmap_indexes`](../crates/cb-hash-and-bitmap-indexes/) ✅<br>[`hash_functions`](../examples/data_structures/hash_functions.rs) ✅ |
| 08 Indexes & Filters I (B+tree, tries, skip lists) | [`bplus_tree`](../examples/data_structures/bplus_tree.rs) ✅<br>[`trie_radix`](../examples/data_structures/trie_radix.rs) ✅<br>[`skiplist`](../examples/data_structures/skiplist.rs) ✅<br>[`btree_bulk_load_prefix_compression`](../examples/data_structures/btree_bulk_load_prefix_compression.rs) ✅<br>[`disk_btree_on_buffer_pool`](../crates/cb-disk-btree-on-buffer-pool/) ✅<br>[`cow_btree`](../crates/cb-cow-btree/) ✅ |
| 09 Indexes & Filters II (filters, bitmaps, ART) | [`bloom_filter`](../examples/search_vectors/bloom_filter.rs) ✅<br>[`cuckoo_hashing`](../examples/data_structures/cuckoo_hashing.rs) ✅<br>[`bitset_rank_select_roaring`](../examples/data_structures/bitset_rank_select_roaring.rs) ✅<br>[`adaptive_radix_tree`](../examples/data_structures/adaptive_radix_tree.rs) ✅ |
| 10 Index Concurrency Control (latches, crabbing) | [`optimistic_lock_coupling_btree`](../examples/data_structures/optimistic_lock_coupling_btree.rs) ✅<br>[`bw_tree_latch_free`](../crates/cb-bw-tree-latch-free/) ✅ |
| 11 Sorting & Aggregation Algorithms | [`sorting_networks_external_sort`](../examples/algorithms/sorting_networks_external_sort.rs) ✅<br>[`external_sort_hash_aggregation`](../examples/database/external_sort_hash_aggregation.rs) ✅ |
| 12 Joins Algorithms | [`join_algorithms`](../examples/database/join_algorithms.rs) ✅ |
| 13 Query Execution I (processing models) | [`volcano_vectorized_push`](../examples/database/volcano_vectorized_push.rs) ✅ |
| 14 Query Execution II (parallel execution) | [`parallel_query_morsel_exchange`](../crates/cb-parallel-query-morsel-exchange/) ✅ |
| 15-16 Query Planning & Optimization I-II | [`query_optimizer`](../crates/cb-query-optimizer/) ✅<br>[`cascades_memo_optimizer`](../crates/cb-cascades-memo-optimizer/) ✅ |
| 17 Concurrency Control Theory | [`transaction_theory_serializability`](../examples/database/transaction_theory_serializability.rs) ✅ |
| 18 Two-Phase Locking | [`lock_manager_deadlock`](../examples/database/lock_manager_deadlock.rs) ✅ |
| 19 Timestamp Ordering Concurrency Control | [`timestamp_ordering_occ`](../examples/database/timestamp_ordering_occ.rs) ✅ |
| 20 Multi-Version Concurrency Control | [`mvcc_snapshot_isolation`](../examples/database/mvcc_snapshot_isolation.rs) ✅<br>[`mvcc_version_storage_gc`](../crates/cb-mvcc-version-storage-gc/) ✅<br>[`heap_vacuum_toast_hot`](../crates/cb-heap-vacuum-toast-hot/) ✅<br>[`ssi_serializable_snapshot_isolation`](../crates/cb-ssi-serializable-snapshot-isolation/) ✅ |
| 21 Database Logging | [`wal_append_log`](../examples/os_and_storage/wal_append_log.rs) ✅<br>[`logging_schemes_group_commit`](../crates/cb-logging-schemes-group-commit/) ✅ |
| 22 Database Recovery | [`aries_recovery`](../examples/database/aries_recovery.rs) ✅<br>[`crash_consistency_fault_fs`](../crates/cb-crash-consistency-fault-fs/) ✅ |
| 23-24 Distributed Database Systems I-II | [`two_phase_commit`](../crates/cb-two-phase-commit/) ✅<br>[`raft_consensus`](../crates/cb-raft-consensus/) ✅<br>[`raft_membership_snapshots_multiraft`](../crates/cb-raft-membership-snapshots-multiraft/) ✅<br>[`paxos_basic_and_multi`](../crates/cb-paxos-basic-and-multi/) ✅<br>[`quorum_replication_dynamo`](../examples/distributed/quorum_replication_dynamo.rs) ✅<br>[`distributed_query_shuffle_broadcast_join`](../examples/database/distributed_query_shuffle_broadcast_join.rs) ✅ |
| Projects: buffer pool, B+tree index, query executors, MVCC transactions | [`buffer_pool_clock`](../examples/database/buffer_pool_clock.rs) ✅<br>[`bplus_tree`](../examples/data_structures/bplus_tree.rs) ✅<br>[`disk_btree_on_buffer_pool`](../crates/cb-disk-btree-on-buffer-pool/) ✅<br>[`tiny_sql_engine`](../crates/cb-tiny-sql-engine/) ✅<br>[`mvcc_snapshot_isolation`](../examples/database/mvcc_snapshot_isolation.rs) ✅ |

How to use: read the lecture's papers, attempt the recipe's asserts yourself (see ../HOW_TO_STUDY.md), then compare.
