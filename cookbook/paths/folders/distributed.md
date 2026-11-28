# Chapter `distributed`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`retry_backoff_jitter`](../../examples/distributed/retry_backoff_jitter.rs) | simple | exponential backoff with full jitter. |
| 2 | [`clock_sync_and_trace_context`](../../examples/distributed/clock_sync_and_trace_context.rs) | intermediate | clock synchronisation (Cristian, NTP, Berkeley, slew vs step) and W3C Trace Context |
| 3 | [`consistent_hashing`](../../examples/distributed/consistent_hashing.rs) | intermediate | consistent hashing ring with virtual nodes. |
| 4 | [`crdt_todo_app_no_db`](../../examples/distributed/crdt_todo_app_no_db.rs) | intermediate | an offline-first collaborative TODO list with NO database: composed CRDTs + three list orderings (RGA, Logoot/LSEQ, Fugue). |
| 5 | [`hash_partitioning`](../../examples/distributed/hash_partitioning.rs) | intermediate | partitioning keys across N nodes: modulo, consistent-hash ring, rendezvous (HRW), Jump Consistent Hash, Maglev table. |
| 6 | [`record_batch_codec`](../../examples/distributed/record_batch_codec.rs) | intermediate | a Kafka-style record batch codec: zigzag varints, CRC32C, delta-encoded records, zero-copy decode. |
| 7 | [`token_bucket`](../../examples/distributed/token_bucket.rs) | intermediate | token-bucket rate limiter with an injectable clock. |
| 8 | [`vector_clocks_hlc`](../../examples/distributed/vector_clocks_hlc.rs) | intermediate | Lamport clocks, vector clocks / version vectors, hybrid logical clocks and causal delivery. |
| 9 | [`abd_register_simulation`](../../examples/distributed/abd_register_simulation.rs) | advanced | deterministic simulation of an ABD atomic register, with a tape of choices and a shrinker |
| 10 | [`chandy_lamport_snapshot`](../../examples/distributed/chandy_lamport_snapshot.rs) | advanced | Chandy-Lamport distributed snapshot (consistent cuts) on FIFO channels |
| 11 | [`crdt_block_editor_notion_like`](../../examples/distributed/crdt_block_editor_notion_like.rs) | advanced | a Notion/Outline-like block editor as a CRDT: a movable block TREE, Fugue text per block, Peritext-style marks, split/merge, undo and Markdown/HTML rendering. |
| 12 | [`crdt_fugue_text_editor`](../../examples/distributed/crdt_fugue_text_editor.rs) | advanced | a collaborative plain-text engine: Fugue (and a YATA/Yjs-style integrate to compare) with an O(log n) order-statistic treap, run-length ops, stable cursors, undo/redo and a diff adapter. |
| 13 | [`crdts`](../../examples/distributed/crdts.rs) | advanced | state-based CRDTs (counters, registers, sets, map) plus an RGA sequence CRDT, verified by law tests. |
| 14 | [`deterministic_simulation_testing`](../../examples/distributed/deterministic_simulation_testing.rs) | advanced | deterministic simulation testing (FoundationDB / TigerBeetle style): a Raft KV store in one thread with simulated time, network and disk |
| 15 | [`kafka_log_model`](../../examples/distributed/kafka_log_model.rs) | advanced | a model of Kafka's core: partitioned segmented logs, retention, compaction, idempotent producer, consumer groups, replication. |
| 16 | [`linearizability_checker`](../../examples/distributed/linearizability_checker.rs) | advanced | linearizability checker (Wing-Gong search with memoisation) vs sequential models |
| 17 | [`operational_transform`](../../examples/distributed/operational_transform.rs) | advanced | operational transformation (OT) for plain text, with a central-server client/server model. |
| 18 | [`paxos_basic_and_multi`](../../examples/distributed/paxos_basic_and_multi.rs) | advanced | Paxos: single-decree safety under chaos, dueling-proposer livelock, and Multi-Paxos replicated log |
| 19 | [`quorum_replication_dynamo`](../../examples/distributed/quorum_replication_dynamo.rs) | advanced | Dynamo-style quorum replication, hinted handoff, read repair, version vectors |
| 20 | [`raft_consensus`](../../examples/distributed/raft_consensus.rs) | advanced | Raft consensus in a deterministic simulation: elections, log replication, repair, crashes and partitions |
| 21 | [`saga_orchestrator`](../../examples/distributed/saga_orchestrator.rs) | advanced | the saga pattern: distributed transactions without 2PC, via compensation, a durable log and idempotent steps |
| 22 | [`spanner_truetime_commit_wait`](../../examples/distributed/spanner_truetime_commit_wait.rs) | advanced | Spanner external consistency: TrueTime intervals, commit wait, 2PL + 2PC over replicated groups, snapshot reads, safe time. |
| 23 | [`stream_processing_windows`](../../examples/distributed/stream_processing_windows.rs) | advanced | stream processing: event-time windows, watermarks, triggers, late data, aligned checkpoint barriers, exactly-once effects, stream-stream joins, backpressure. |
| 24 | [`swim_gossip`](../../examples/distributed/swim_gossip.rs) | advanced | SWIM failure detection and gossip membership, simulated. |
| 25 | [`two_phase_commit`](../../examples/distributed/two_phase_commit.rs) | advanced | atomic commit: two-phase commit with write-ahead logs, crash recovery, blocking, presumed abort/commit, and 3PC |
