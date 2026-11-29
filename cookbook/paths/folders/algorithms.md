# Chapter `algorithms`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`dp_memoization`](../../examples/algorithms/dp_memoization.rs) | simple | memoization vs tabulation on coin change, and why greedy is not enough. |
| 2 | [`bipartite_matching`](../../examples/algorithms/bipartite_matching.rs) | intermediate | bipartite matching (Kuhn's augmenting paths): assign each worker to at most one job. |
| 3 | [`bit_manipulation_real_world`](../../examples/algorithms/bit_manipulation_real_world.rs) | intermediate | bit manipulation with REAL examples: flags, CIDR, packed headers, Snowflake/ULID ids, bit streams, chess bitboards, bitmask DP, XOR tricks, Rust pitfalls. |
| 4 | [`bit_tricks`](../../examples/algorithms/bit_tricks.rs) | intermediate | bit-twiddling toolbox (Hacker's Delight / TAOCP 7.1.3), every trick checked against std or a naive loop. |
| 5 | [`csr_graph`](../../examples/algorithms/csr_graph.rs) | intermediate | CSR (compressed sparse row) graph: counting-sort build, reverse graph, BFS and PageRank vs Vec<Vec<u32>>. |
| 6 | [`dijkstra`](../../examples/algorithms/dijkstra.rs) | intermediate | Dijkstra's shortest paths with a binary heap (lazy deletion) and path reconstruction. |
| 7 | [`dp_count_paths`](../../examples/algorithms/dp_count_paths.rs) | intermediate | counting routes through a DAG: top-down memoization vs bottom-up, on the same recurrence. |
| 8 | [`dp_edit_distance`](../../examples/algorithms/dp_edit_distance.rs) | intermediate | edit distance (Levenshtein) and "did you mean ...?" suggestions. |
| 9 | [`dp_knapsack`](../../examples/algorithms/dp_knapsack.rs) | intermediate | 0/1 knapsack: pick items under a capacity to maximise value, and recover WHICH items. |
| 10 | [`dp_lcs_diff`](../../examples/algorithms/dp_lcs_diff.rs) | intermediate | what changed between two versions of a text: a longest-common-subsequence table, and Myers' shortest edit script. |
| 11 | [`greedy_and_interval_algorithms`](../../examples/algorithms/greedy_and_interval_algorithms.rs) | intermediate | greedy algorithms and interval problems, each with its proof technique AND a counterexample where the tempting greedy fails. |
| 12 | [`index_graph`](../../examples/algorithms/index_graph.rs) | intermediate | index-based graph, interning names once, iterative BFS. |
| 13 | [`shortest_path_zoo`](../../examples/algorithms/shortest_path_zoo.rs) | intermediate | shortest-path zoo: Bellman-Ford, Floyd-Warshall, A*, bidirectional BFS, 0-1 BFS (and which to choose). |
| 14 | [`union_find`](../../examples/algorithms/union_find.rs) | intermediate | union-find (disjoint sets): keep items in groups while "these two belong together" facts arrive. |
| 15 | [`aho_corasick`](../../examples/algorithms/aho_corasick.rs) | advanced | Aho-Corasick multi-pattern matching: trie + failure links + dictionary links. |
| 16 | [`algorithmic_optimization_toolbox`](../../examples/algorithms/algorithmic_optimization_toolbox.rs) | advanced | algorithmic optimisation toolbox: naive vs optimised pairs with asserted operation counts. |
| 17 | [`amortized_analysis_online_algorithms`](../../examples/algorithms/amortized_analysis_online_algorithms.rs) | advanced | amortised analysis (aggregate / accounting / potential) and online algorithms (competitive analysis). |
| 18 | [`approximation_randomized_algorithms`](../../examples/algorithms/approximation_randomized_algorithms.rs) | advanced | approximation algorithms with proven ratios, and randomised algorithms with measured error probabilities. |
| 19 | [`backtracking_branch_bound`](../../examples/algorithms/backtracking_branch_bound.rs) | advanced | backtracking, branch and bound, and constraint propagation on NP-hard problems. |
| 20 | [`combinatorial_generation`](../../examples/algorithms/combinatorial_generation.rs) | advanced | generating combinatorial objects as iterators (Gray codes, combinations, permutations, partitions, Catalan, necklaces, de Bruijn). |
| 21 | [`combo_algorithms`](../../examples/algorithms/combo_algorithms.rs) | advanced | problems that need several data structures working together. |
| 22 | [`dp_zoo`](../../examples/algorithms/dp_zoo.rs) | advanced | a zoo of DP shapes, each with a brute-force oracle and seeded differential tests. |
| 23 | [`heuristics_zoo`](../../examples/algorithms/heuristics_zoo.rs) | advanced | heuristics and approximation zoo, each checked against an exact solver on small instances. |
| 24 | [`kway_merge_family`](../../examples/algorithms/kway_merge_family.rs) | advanced | the k-way merge family: heap, loser tree, lazy iterator, LSM compaction, merge path. |
| 25 | [`linear_programming_simplex`](../../examples/algorithms/linear_programming_simplex.rs) | advanced | linear programming: the simplex method, duality, sensitivity, LP models, branch and bound. |
| 26 | [`max_flow_dinic`](../../examples/algorithms/max_flow_dinic.rs) | advanced | max-flow with Dinic's algorithm, min-cut extraction, bipartite matching and project selection. |
| 27 | [`mst_bridges`](../../examples/algorithms/mst_bridges.rs) | advanced | minimum spanning tree (Prim, Kruskal) and bridges / articulation points via iterative low-link DFS. |
| 28 | [`problem_modeling_reductions`](../../examples/algorithms/problem_modeling_reductions.rs) | advanced | problem modeling by reduction (Skiena): puzzles as shortest paths, 2-SAT, assignment, bipartite, scheduling, Steiner, Kadane, sorting. |
| 29 | [`procedural_puzzles`](../../examples/algorithms/procedural_puzzles.rs) | advanced | procedural puzzles with ASCII pictures: mazes, Sudoku, queens, WFC, tours, Hanoi, Gray codes. |
| 30 | [`sat_solver_cdcl`](../../examples/algorithms/sat_solver_cdcl.rs) | advanced | a SAT solver, from DPLL to CDCL (watched literals, 1UIP learning, VSIDS, restarts), plus problem encodings. |
| 31 | [`sorting_networks_external_sort`](../../examples/algorithms/sorting_networks_external_sort.rs) | advanced | TAOCP Vol 3 sorting: sorting networks (0-1 principle), merge insertion, replacement selection, external k-way merge, optimal BST (Knuth). |
| 32 | [`sorting_searching`](../../examples/algorithms/sorting_searching.rs) | advanced | sorting and searching toolkit, differential-tested against std. |
| 33 | [`string_algos`](../../examples/algorithms/string_algos.rs) | advanced | KMP, Z-algorithm, Rabin-Karp and the suffix array + Kasai LCP, with differential tests. |
| 34 | [`tarjan_scc`](../../examples/algorithms/tarjan_scc.rs) | advanced | strongly connected components (iterative Tarjan): find circular groups in a directed graph. |
