# Chapter `search_vectors`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`ann_evaluation_harness`](../../examples/search_vectors/ann_evaluation_harness.rs) | intermediate | evaluating ANN indexes honestly: recall definitions, Pareto curves, tail latency, dataset difficulty (contrast, LID, hubness), out-of-distribution queries. |
| 2 | [`bloom_filter`](../../examples/search_vectors/bloom_filter.rs) | intermediate | Bloom filter: "definitely not present" vs "probably present". |
| 3 | [`dimensionality_reduction_jl_pca`](../../examples/search_vectors/dimensionality_reduction_jl_pca.rs) | intermediate | dimensionality reduction for vector search: Johnson-Lindenstrauss projections (Gaussian, sparse, Hadamard), PCA, whitening, OPQ-style rotation before PQ, Matryoshka-style prefixes. |
| 4 | [`knn_bruteforce`](../../examples/search_vectors/knn_bruteforce.rs) | intermediate | brute-force cosine kNN with a top-k heap: the baseline every ANN index is measured against. |
| 5 | [`ranking_quality`](../../examples/search_vectors/ranking_quality.rs) | intermediate | precision, recall, reciprocal rank, average precision and nDCG, with ties, missing judgements and a paired comparison of two rankers. |
| 6 | [`scalar_binary_quantization_rescoring`](../../examples/search_vectors/scalar_binary_quantization_rescoring.rs) | intermediate | scalar, binary and RaBitQ-style quantisation with oversample-and-rescore, compared with product quantisation. |
| 7 | [`vector_distance_kernels_simd`](../../examples/search_vectors/vector_distance_kernels_simd.rs) | intermediate | distance kernels for vector search: scalar, multi-accumulator, autovectorised, AVX2/FMA and NEON, f16/bf16/i8 storage. |
| 8 | [`autocomplete_engine`](../../examples/search_vectors/autocomplete_engine.rs) | advanced | type-ahead autocomplete: trie with cached top-k, decayed scores, bounded fuzzy search. |
| 9 | [`filtered_ann_hybrid_search`](../../examples/search_vectors/filtered_ann_hybrid_search.rs) | advanced | filtered ANN (pre / post / in-algorithm filtering with a selectivity planner) and hybrid BM25 + vector search with RRF. |
| 10 | [`hnsw_lite`](../../examples/search_vectors/hnsw_lite.rs) | advanced | a simplified HNSW: layered proximity graphs, greedy descent, best-first search with `ef`. |
| 11 | [`ivf_flat`](../../examples/search_vectors/ivf_flat.rs) | advanced | IVF-Flat: k-means partitions the vectors into inverted lists; search probes only the nearest few lists. |
| 12 | [`product_quantization`](../../examples/search_vectors/product_quantization.rs) | advanced | Product Quantization: compress vectors to m bytes and search with Asymmetric Distance Computation (ADC). |
| 13 | [`spann_disk_ivf_lite`](../../examples/search_vectors/spann_disk_ivf_lite.rs) | advanced | SPANN-style disk-resident ANN: centroids in RAM, posting lists on a simulated SSD, boundary replication, query-aware pruning, I/O accounting vs a DiskANN-style graph. |
| 14 | [`trigram_index`](../../examples/search_vectors/trigram_index.rs) | advanced | trigram inverted index: filter with the index, then verify. |
| 15 | [`vamana_diskann_lite`](../../examples/search_vectors/vamana_diskann_lite.rs) | advanced | a DiskANN / Vamana-style single-layer graph index with GreedySearch, RobustPrune and "node read" accounting. |
| 16 | [`vector_index_updates_persistence`](../../examples/search_vectors/vector_index_updates_persistence.rs) | advanced | operating a vector index: deletes (tombstone vs graph repair vs rebuild), LSM segments, WAL, snapshots, crash recovery. |
| 17 | [`mini_vector_database`](../../examples/search_vectors/mini_vector_database.rs) | capstone | mini_vector_database |
