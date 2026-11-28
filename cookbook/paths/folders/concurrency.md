# Chapter `concurrency`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`cache_line_distance`](../../examples/concurrency/cache_line_distance.rs) | intermediate | how far apart must two busy counters be? |
| 2 | [`crossbeam_select_channels`](../../examples/concurrency/crossbeam_select_channels.rs) | intermediate | crossbeam-channel patterns: rendezvous, select!, timers, pipelines, request/reply, broadcast. |
| 3 | [`joinset_semaphore`](../../examples/concurrency/joinset_semaphore.rs) | intermediate | bounded concurrency with JoinSet + Semaphore, and CHECKING the bound. |
| 4 | [`rayon_data_parallelism`](../../examples/concurrency/rayon_data_parallelism.rs) | intermediate | data parallelism with rayon: parallel iterators, fold/reduce, join, scope, thread pools. |
| 5 | [`sharded_map`](../../examples/concurrency/sharded_map.rs) | intermediate | a concurrent HashMap by lock striping: N shards, each `RwLock<HashMap>`. |
| 6 | [`shared_state`](../../examples/concurrency/shared_state.rs) | intermediate | shared state: `Arc<Mutex<_>>` vs an actor that owns the state. |
| 7 | [`threads_channels`](../../examples/concurrency/threads_channels.rs) | intermediate | OS threads: spawn/join, scoped threads, channels, and what `Send`/`Sync` mean. |
| 8 | [`actor_model`](../../examples/concurrency/actor_model.rs) | advanced | a small actor framework on tokio: mailboxes, request/reply, supervision with restarts, registry. |
| 9 | [`atomics_ordering`](../../examples/concurrency/atomics_ordering.rs) | advanced | atomics, and what `Ordering` actually buys you. |
| 10 | [`concurrent_counters_and_statistics`](../../examples/concurrency/concurrent_counters_and_statistics.rs) | advanced | concurrent counters and statistics: sharded, thread-local+flush, sloppy, Morris, histograms, HyperLogLog merge. |
| 11 | [`concurrent_hashmap_designs`](../../examples/concurrency/concurrent_hashmap_designs.rs) | advanced | concurrent hash map designs: lock striping, per-bucket RwLock, seqlock readers, incremental resize. |
| 12 | [`concurrent_skiplist_btree_ordered_map`](../../examples/concurrency/concurrent_skiplist_btree_ordered_map.rs) | advanced | concurrent ordered map: the lazy skip list (Herlihy, Lev, Luchangco, Shavit) with range scans. |
| 13 | [`epoch_hazard_pointer_reclamation`](../../examples/concurrency/epoch_hazard_pointer_reclamation.rs) | advanced | safe memory reclamation for lock-free structures: leak vs hazard pointers vs epochs. |
| 14 | [`lockfree_stack_aba`](../../examples/concurrency/lockfree_stack_aba.rs) | advanced | lock-free Treiber stack, the ABA problem, and tagged heads that defeat it. |
| 15 | [`locks_deadlocks`](../../examples/concurrency/locks_deadlocks.rs) | advanced | Mutex, RwLock, poisoning, lock ordering, try_lock, and Condvar. |
| 16 | [`memory_ordering_litmus`](../../examples/concurrency/memory_ordering_litmus.rs) | advanced | memory-ordering litmus tests with real threads: message passing, store buffering, spinlock, fences. |
| 17 | [`model_checker_for_concurrent_code`](../../examples/concurrency/model_checker_for_concurrent_code.rs) | advanced | a mini loom: exhaustive interleaving exploration with sleep sets and a store-buffer (TSO) memory model. |
| 18 | [`mpmc_bounded_queue`](../../examples/concurrency/mpmc_bounded_queue.rs) | advanced | bounded lock-free MPMC queue (Vyukov style): a ring of sequence-numbered cells. |
| 19 | [`mpmc_queues_michael_scott_and_combining`](../../examples/concurrency/mpmc_queues_michael_scott_and_combining.rs) | advanced | four MPMC queues side by side: Michael-Scott (tagged indices), two-lock, flat combining, bounded ring. |
| 20 | [`mutex_condvar_channel`](../../examples/concurrency/mutex_condvar_channel.rs) | advanced | build locks, a condvar, a bounded MPMC channel, a semaphore and a barrier from simpler pieces. |
| 21 | [`own_arc_refcount`](../../examples/concurrency/own_arc_refcount.rs) | advanced | your own `Arc<T>` and `Weak<T>` from scratch: atomic refcounts, Release/Acquire on drop, CAS upgrade. |
| 22 | [`read_copy_update_and_hazard_patterns`](../../examples/concurrency/read_copy_update_and_hazard_patterns.rs) | advanced | read-mostly sharing patterns: RCU with grace periods, left-right, and cached ArcSwap-style pointers. |
| 23 | [`seqlock_and_priority_inversion`](../../examples/concurrency/seqlock_and_priority_inversion.rs) | advanced | seqlock for tear-free multi-word reads, and priority inversion vs inheritance vs ceiling. |
| 24 | [`snapshot_cow_rcu`](../../examples/concurrency/snapshot_cow_rcu.rs) | advanced | read-mostly shared state with copy-on-write snapshots (RCU style). |
| 25 | [`spsc_ring_buffer`](../../examples/concurrency/spsc_ring_buffer.rs) | advanced | a lock-free single-producer single-consumer (SPSC) bounded ring buffer. |
| 26 | [`structured_concurrency_cancellation`](../../examples/concurrency/structured_concurrency_cancellation.rs) | advanced | structured concurrency on tokio: CancellationToken tree, TaskTracker, fail-fast Scope, shutdown ordering. |
| 27 | [`thread_pool_work_stealing`](../../examples/concurrency/thread_pool_work_stealing.rs) | advanced | a work-stealing thread pool on crossbeam-deque vs a single shared-queue pool |
