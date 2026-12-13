# Track: Data structures and algorithms in Rust

About 6 weeks; interview files double as timed practice.

**How to work each step:** read the header, predict the asserts, blank the file and rebuild it from memory (`./study.sh NAME`), then mutate it. Details in [HOW_TO_STUDY.md](../../HOW_TO_STUDY.md). Checkpoint = you can explain the step's goal in five lines without looking.

### Step 1: Linear and hashing

**Goal:** The workhorses.

| # | Recipe | Why here |
|---|---|---|
| 1.1 | [`heap_patterns`](../../examples/data_structures/heap_patterns.rs) · intermediate | Heaps, tie-breaking, top-k. |
| 1.2 | [`ring_buffer_zoo`](../../examples/data_structures/ring_buffer_zoo.rs) · intermediate | Circular buffers. |
| 1.3 | [`hash_functions`](../../examples/data_structures/hash_functions.rs) · intermediate | Why hash choice matters. |
| 1.4 | [`open_addressing_map`](../../examples/data_structures/open_addressing_map.rs) · advanced | Build a hash map. |
| 1.5 | [`lru_cache`](../../examples/data_structures/lru_cache.rs) · advanced | Hash map + list. |
| 1.6 | [`cache_policy_zoo`](../../examples/data_structures/cache_policy_zoo.rs) · advanced | FIFO/LRU/LFU/CLOCK/2Q/ARC/SIEVE compared. |

### Step 2: Trees and tries

**Goal:** Ordered and prefix structures.

| # | Recipe | Why here |
|---|---|---|
| 2.1 | [`binary_trees_in_rust`](../../crates/cb-binary-trees-in-rust/) · intermediate | Ownership of recursive types. |
| 2.2 | [`trie_radix`](../../examples/data_structures/trie_radix.rs) · intermediate | Tries and radix trees. |
| 2.3 | [`treap_interval`](../../examples/data_structures/treap_interval.rs) · advanced | Balanced and interval trees. |
| 2.4 | [`segment_fenwick`](../../examples/data_structures/segment_fenwick.rs) · intermediate | Range queries. |
| 2.5 | [`skiplist`](../../examples/data_structures/skiplist.rs) · advanced | Probabilistic ordered list. |
| 2.6 | [`bplus_tree`](../../examples/data_structures/bplus_tree.rs) · advanced | Database-style trees. |

### Step 3: Graphs and DP

**Goal:** Modelling problems.

| # | Recipe | Why here |
|---|---|---|
| 3.1 | [`index_graph`](../../examples/algorithms/index_graph.rs) · intermediate | Vec-index graphs (the Rust way). |
| 3.2 | [`csr_graph`](../../examples/algorithms/csr_graph.rs) · intermediate | Compressed sparse rows. |
| 3.3 | [`dijkstra`](../../examples/algorithms/dijkstra.rs) · intermediate | Shortest paths. |
| 3.4 | [`union_find`](../../examples/algorithms/union_find.rs) · intermediate | Disjoint sets. |
| 3.5 | [`dp_memoization`](../../examples/algorithms/dp_memoization.rs) · simple | Memo vs tabulation. |
| 3.6 | [`dp_zoo`](../../examples/algorithms/dp_zoo.rs) · advanced | Recognise the DP shape. |
| 3.7 | [`max_flow_dinic`](../../examples/algorithms/max_flow_dinic.rs) · advanced | Flows and matching. |

### Step 4: Strings and search

**Goal:** Text structure.

| # | Recipe | Why here |
|---|---|---|
| 4.1 | [`string_algos`](../../examples/algorithms/string_algos.rs) · advanced | KMP, Z, rolling hash. |
| 4.2 | [`aho_corasick`](../../examples/algorithms/aho_corasick.rs) · advanced | Multi-pattern search. |
| 4.3 | [`tries_core_questions`](../../examples/interview/tries_core_questions.rs) · intermediate | Interview trie set. |
| 4.4 | [`tries_advanced_questions`](../../examples/interview/tries_advanced_questions.rs) · advanced | Word Search II, XOR tries. |
| 4.5 | [`bloom_filter`](../../examples/search_vectors/bloom_filter.rs) · intermediate | Probabilistic membership. |

### Step 5: Interview practice

**Goal:** Retrieval practice: timer, scratch file, oracle.

| # | Recipe | Why here |
|---|---|---|
| 5.1 | [`arrays_strings_hashmap_questions`](../../examples/interview/arrays_strings_hashmap_questions.rs) · intermediate | Hash maps and prefix sums. |
| 5.2 | [`arrays_two_pointers_questions`](../../examples/interview/arrays_two_pointers_questions.rs) · intermediate | Two pointers. |
| 5.3 | [`arrays_kadane_stock_interval_questions`](../../examples/interview/arrays_kadane_stock_interval_questions.rs) · intermediate | Running best and sorted sweeps. |
| 5.4 | [`arrays_in_place_bit_questions`](../../examples/interview/arrays_in_place_bit_questions.rs) · intermediate | In-place tricks and bits. |
| 5.5 | [`strings_sliding_window_questions`](../../examples/interview/strings_sliding_window_questions.rs) · intermediate | Sliding windows and palindromes. |
| 5.6 | [`strings_parsing_questions`](../../examples/interview/strings_parsing_questions.rs) · intermediate | Parsing and building strings. |
| 5.7 | [`arrays_matrix_binary_search_questions`](../../examples/interview/arrays_matrix_binary_search_questions.rs) · intermediate | Matrices and binary search. |
| 5.8 | [`stacks_parsing_questions`](../../examples/interview/stacks_parsing_questions.rs) · intermediate | Parsing with a stack. |
| 5.9 | [`stacks_queues_design_questions`](../../examples/interview/stacks_queues_design_questions.rs) · intermediate | Stack and queue designs. |
| 5.10 | [`stacks_monotonic_deque_questions`](../../examples/interview/stacks_monotonic_deque_questions.rs) · intermediate | Monotonic stacks and deques. |
| 5.11 | [`heaps_top_k_merge_questions`](../../examples/interview/heaps_top_k_merge_questions.rs) · intermediate | Heaps for top k and merging. |
| 5.12 | [`heaps_streams_scheduling_questions`](../../examples/interview/heaps_streams_scheduling_questions.rs) · intermediate | Heaps over time. |
| 5.13 | [`stacks_queues_heaps_questions`](../../examples/interview/stacks_queues_heaps_questions.rs) · intermediate | Build a binary heap. |
| 5.14 | [`linked_lists_in_rust`](../../examples/interview/linked_lists_in_rust.rs) · intermediate | Why linked lists are hard in Rust. |
| 5.15 | [`linked_lists_one_pass_edits`](../../examples/interview/linked_lists_one_pass_edits.rs) · intermediate | One-pass list edits. |
| 5.16 | [`linked_lists_puzzles`](../../examples/interview/linked_lists_puzzles.rs) · intermediate | List puzzles. |
| 5.17 | [`linked_lists_shapes_beyond_box`](../../examples/interview/linked_lists_shapes_beyond_box.rs) · intermediate | Shapes Box cannot hold. |
| 5.18 | [`linked_lists_stack_and_drop`](../../examples/interview/linked_lists_stack_and_drop.rs) · intermediate | Why dropping a long list overflows. |
| 5.19 | [`linked_lists_with_back_pointers`](../../examples/interview/linked_lists_with_back_pointers.rs) · advanced | Doubly linked lists. |
| 5.20 | [`graphs_basics_questions`](../../examples/interview/graphs_basics_questions.rs) · advanced | Graph basics. |
| 5.21 | [`graphs_grid_dfs_questions`](../../examples/interview/graphs_grid_dfs_questions.rs) · advanced | Grids as graphs. |
| 5.22 | [`graphs_grid_bfs_questions`](../../examples/interview/graphs_grid_bfs_questions.rs) · advanced | BFS on grids. |
| 5.23 | [`graphs_grid_border_questions`](../../examples/interview/graphs_grid_border_questions.rs) · advanced | Search from the border. |
| 5.24 | [`graphs_implicit_bfs_questions`](../../examples/interview/graphs_implicit_bfs_questions.rs) · advanced | BFS over generated states. |
| 5.25 | [`graphs_coloring_bridges_euler_questions`](../../examples/interview/graphs_coloring_bridges_euler_questions.rs) · advanced | DFS structure. |
| 5.26 | [`graphs_and_union_find_questions`](../../examples/interview/graphs_and_union_find_questions.rs) · advanced | Union-find. |
| 5.27 | [`graphs_shortest_path_mst_questions`](../../examples/interview/graphs_shortest_path_mst_questions.rs) · advanced | Weighted graphs. |
| 5.28 | [`dp_and_backtracking_questions`](../../examples/interview/dp_and_backtracking_questions.rs) · advanced | DP on a line. |
| 5.29 | [`dp_knapsack_coin_change_questions`](../../examples/interview/dp_knapsack_coin_change_questions.rs) · advanced | Coin change and knapsack. |
| 5.30 | [`dp_two_string_questions`](../../examples/interview/dp_two_string_questions.rs) · advanced | DP over two strings. |
| 5.31 | [`dp_grid_questions`](../../examples/interview/dp_grid_questions.rs) · advanced | DP on grids. |
| 5.32 | [`dp_state_machine_questions`](../../examples/interview/dp_state_machine_questions.rs) · advanced | DP as a state machine. |
| 5.33 | [`dp_matching_interval_questions`](../../examples/interview/dp_matching_interval_questions.rs) · advanced | Hard DP. |
| 5.34 | [`backtracking_subsets_permutations_questions`](../../examples/interview/backtracking_subsets_permutations_questions.rs) · advanced | Backtracking basics. |
| 5.35 | [`backtracking_strings_grid_questions`](../../examples/interview/backtracking_strings_grid_questions.rs) · advanced | Backtracking over strings and grids. |
| 5.36 | [`backtracking_constraint_questions`](../../examples/interview/backtracking_constraint_questions.rs) · advanced | Constraint search. |
| 5.37 | [`intervals_greedy_bit_questions`](../../examples/interview/intervals_greedy_bit_questions.rs) · intermediate | Intervals. |
| 5.38 | [`intervals_sweep_questions`](../../examples/interview/intervals_sweep_questions.rs) · intermediate | Intervals with a sweep. |
| 5.39 | [`jump_game_and_greedy_questions`](../../examples/interview/jump_game_and_greedy_questions.rs) · intermediate | Greedy. |
| 5.40 | [`key_bit_tricks_questions`](../../examples/interview/key_bit_tricks_questions.rs) · intermediate | Bit tricks. |
| 5.41 | [`key_bit_tricks_with_rust_pitfalls`](../../examples/interview/key_bit_tricks_with_rust_pitfalls.rs) · intermediate | Bit tricks, part two. |
| 5.42 | [`implement_std_from_scratch`](../../examples/interview/implement_std_from_scratch.rs) · advanced | Implement Vec. |
| 5.43 | [`implement_std_from_scratch_box_and_rc`](../../examples/interview/implement_std_from_scratch_box_and_rc.rs) · advanced | Implement Box and Rc. |
| 5.44 | [`implement_std_from_scratch_stacks_and_queues`](../../examples/interview/implement_std_from_scratch_stacks_and_queues.rs) · advanced | Stacks and queues by hand. |
| 5.45 | [`implement_std_from_scratch_hashmap_and_string`](../../examples/interview/implement_std_from_scratch_hashmap_and_string.rs) · advanced | Implement HashMap and String. |
| 5.46 | [`implement_std_from_scratch_iterators_and_option`](../../examples/interview/implement_std_from_scratch_iterators_and_option.rs) · advanced | Iterator adapters and Option. |
| 5.47 | [`implement_std_from_scratch_spinlock_and_scope`](../../examples/interview/implement_std_from_scratch_spinlock_and_scope.rs) · advanced | A spinlock and scoped threads. |
| 5.48 | [`implement_std_from_scratch_cow_and_errors`](../../examples/interview/implement_std_from_scratch_cow_and_errors.rs) · advanced | Cow and error types. |
| 5.49 | [`implement_std_from_scratch_closures_and_operators`](../../examples/interview/implement_std_from_scratch_closures_and_operators.rs) · advanced | Closures, Display, operators. |
