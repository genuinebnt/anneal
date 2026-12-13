//! RECIPE 887 (algorithms): the k-way merge family: heap, loser tree, lazy iterator, LSM compaction, merge path.
//! LEVEL: advanced
//! Use in: external sort, LSM-tree compaction, merging sorted shards/logs, top-k, parallel merge.   Run: cargo run --release -p cb-kway-merge-family
//! COMMON USES: external merge sort passes in databases, LSM compaction (newest wins, tombstones), merging per-shard
//!   sorted query results, log aggregation, "k-th smallest" interview problems, Timsort's galloping merge, parallel merge.
//! Course: CMU 15-445 (external merge sort, LSM trees) for the database uses.
//!
//! WHAT: one idea (repeatedly take the smallest head among k sorted sources) and its many costumes. Part 1 compares
//! a binary-heap merge with a loser (tournament) tree by COUNTING key comparisons: the heap needs about 2 log k per
//! output (compare the two children, then the better child with the parent), the loser tree needs about log k because
//! each node remembers who LOST the match, so after a source advances it replays only its own leaf-to-root path.
//! Part 2 is a lazy `Iterator` adapter generic over `Ord`, stable on ties by source index (the tie-break is part of the
//! heap key). Part 3 applies it: external-sort passes with block buffers and IO counts, LSM compaction with newest-wins
//! dedupe and tombstones, k sorted linked lists. Part 4 is the interview classics that are all "k-way merge in disguise":
//! smallest range covering one element of each list, k-th smallest in a sorted matrix, k smallest pair sums, k-th ugly
//! number, top-k from a stream, median of k sorted arrays. Part 5 is two-way merge variants: galloping (Timsort), branchless,
//! and merge path (split the output by anti-diagonals so p threads merge independent slices).
//! WHY the stable tie-break matters: LSM compaction must prefer the newest run, a database sort-merge join must keep
//! input order, and parallel merge must give the same bytes as the sequential one.
//! Every piece is checked against a "concatenate and sort" oracle on 2000 seeded random inputs including empty lists,
//! many duplicates and all-equal keys. Comparison counts are asserted (loser tree total <= heap total); timings are not.
//! Read: https://en.wikipedia.org/wiki/K-way_merge_algorithm and https://en.wikipedia.org/wiki/Tournament_sort and
//!   https://github.com/python/cpython/blob/main/Objects/listsort.txt (galloping mode, section "Galloping").
//!   Merge path: Green, McColl, Bader, "GPU Merge Path" (ICS 2012), cited by title only (not re-read here).
//! TRY NEXT:
//!   - [S] Change `loser_tree_merge` to count the sentinel (exhausted-source) comparisons too; does the total still stay <= `heap_merge`? Predict, then print both sums.
//!   - [S] In `gallop_merge` change MIN_GALLOP from 7 to 1 and to 64; which input shape in `main` gets worse for each, and by how many comparisons?
//!   - [M] Replace the `BinaryHeap` inside `KMerge` with your own d-ary heap (d = 4); measure heap comparisons vs d for k = 64 and explain the trend.
//!   - [M] Make `lsm_compact` streaming: take `Vec<Box<dyn Iterator<Item = Kv>>>` and write to a `Write` sink, keeping memory O(k); test against the current oracle.
//!   - [A] PROJECT: combine this with `sorting_networks_external_sort`: build a full external sort (run generation with a replacement-selection tournament, then multi-pass merge with fan-in F) and check IO counts against 2*N/B*(1+passes).
//!   - [A] PROJECT: combine with `thread_pool_work_stealing`: run `merge_path_parallel` as tasks on the pool and compare against the scoped-thread version.

// Read the modules in the order of the parts: the heap and the loser tree (part 1), the lazy adapter (part 2), the
// applications built on it (part 3), the classics in disguise (part 4), then the two-way variants (part 5). The checks,
// and the seeded generator they share, live in `checks/`.
mod applications; // part 3: external sort passes, LSM compaction, k sorted linked lists
mod classics; // part 4: smallest range, matrix k-th, pair sums, ugly numbers, top-k, median of k arrays
mod heap_and_loser_tree; // part 1: binary-heap merge and loser tree, both counting comparisons
mod kmerge; // part 2: the lazy, stable `KMerge` iterator adapter
mod two_way; // part 5: galloping, branchless and merge-path merges

pub mod checks;

pub use applications::{Kv, external_sort, lsm_compact};
pub use classics::{nth_ugly, smallest_range};
pub use heap_and_loser_tree::{heap_merge, loser_tree_merge};
pub use kmerge::{KMerge, kmerge};
pub use two_way::{gallop_merge, merge_path_parallel};
