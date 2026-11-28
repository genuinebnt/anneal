# Chapter `interview`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`arrays_strings_hashmap_questions`](../../examples/interview/arrays_strings_hashmap_questions.rs) | intermediate | arrays, strings, hash maps and bit tricks: the most-asked coding questions, answered in Rust. |
| 2 | [`binary_trees_in_rust`](../../examples/interview/binary_trees_in_rust.rs) | intermediate | binary-tree interview questions in Rust (Option<Box<Tree>>, Option<Rc<RefCell<Tree>>>, Weak parents, arenas). |
| 3 | [`intervals_greedy_bit_questions`](../../examples/interview/intervals_greedy_bit_questions.rs) | intermediate | interval, greedy and bit-manipulation interview questions in Rust (sort + sweep, exchange arguments, XOR/mask tricks), each checked against a brute-force oracle. |
| 4 | [`linked_lists_in_rust`](../../examples/interview/linked_lists_in_rust.rs) | intermediate | linked-list interview questions in Rust (Box lists, Rc sharing, Weak back-pointers, arenas, iterative Drop). |
| 5 | [`rust_errors_iterators_closures_qa`](../../examples/interview/rust_errors_iterators_closures_qa.rs) | intermediate | Error handling, iterators and closures: the everyday idioms interviewers probe. |
| 6 | [`rust_ownership_borrowing_qa`](../../examples/interview/rust_ownership_borrowing_qa.rs) | intermediate | Ownership, borrowing, lifetimes and Drop: the questions every Rust interview opens with. |
| 7 | [`stacks_queues_heaps_questions`](../../examples/interview/stacks_queues_heaps_questions.rs) | intermediate | stack, queue and heap interview questions in Rust (monotonic stacks, deques, BinaryHeap with Reverse, k-way merge). |
| 8 | [`tries_core_questions`](../../examples/interview/tries_core_questions.rs) | intermediate | trie interview questions in Rust: three ways to build a trie, wildcards, prefix tricks, autocomplete, radix tries, Unicode. |
| 9 | [`concurrency_interview_questions`](../../examples/interview/concurrency_interview_questions.rs) | advanced | concurrency interview questions: blocking queue, rate limiter, LRU, RW lock, philosophers, barriers, pools, orderings, Send/Sync. |
| 10 | [`dp_and_backtracking_questions`](../../examples/interview/dp_and_backtracking_questions.rs) | advanced | dynamic programming and backtracking: the most-asked coding questions, answered in Rust. |
| 11 | [`graphs_and_union_find_questions`](../../examples/interview/graphs_and_union_find_questions.rs) | advanced | graphs, grids, BFS/DFS, union-find, shortest paths and MST: the most-asked coding questions in Rust. |
| 12 | [`implement_std_from_scratch`](../../examples/interview/implement_std_from_scratch.rs) | advanced | "implement it yourself" Rust questions: Vec, Box, Rc/Weak, HashMap, String, iterator adapters, Mutex, scope, Cow, errors, operators. |
| 13 | [`rust_async_qa`](../../examples/interview/rust_async_qa.rs) | advanced | Async Rust: futures, Pin, Send across await, blocking the runtime, cancellation and select!. |
| 14 | [`rust_smart_pointers_send_sync_qa`](../../examples/interview/rust_smart_pointers_send_sync_qa.rs) | advanced | Smart pointers, interior mutability, reference cycles, Send/Sync and shared-state concurrency. |
| 15 | [`rust_traits_generics_dispatch_qa`](../../examples/interview/rust_traits_generics_dispatch_qa.rs) | advanced | Traits, generics, dyn dispatch, closures as traits, and the standard conversion/comparison traits. |
| 16 | [`rust_unsafe_memory_layout_qa`](../../examples/interview/rust_unsafe_memory_layout_qa.rs) | advanced | Unsafe Rust, memory layout, numeric edge cases, Drop/leaks, statics and FFI. |
| 17 | [`systems_design_in_code`](../../examples/interview/systems_design_in_code.rs) | advanced | "design it, then code the core": 16 systems-design questions, each with requirements, numbers, a tested core and failure modes. |
| 18 | [`tries_advanced_questions`](../../examples/interview/tries_advanced_questions.rs) | advanced | advanced trie interview questions in Rust: Word Search II, XOR tries, Aho-Corasick streams, prefix+suffix search, palindrome pairs, word squares. |
