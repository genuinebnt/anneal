//! RECIPE 157 (messaging): a model of Kafka's core: partitioned segmented logs, retention, compaction, idempotent producer, consumer groups, replication.
//! LEVEL: advanced
//! Use in: designing/understanding event streaming, queues over logs, CDC pipelines, delivery-semantics reasoning.   Run: cargo run --release -p cb-kafka-log-model
//!
//! WHAT: a deterministic, single-threaded, in-memory model of the ideas that make Kafka work (not its protocol or IO).
//! A TOPIC has P PARTITIONS; each partition is an append-only LOG of records with increasing offsets. Ordering is only
//! guaranteed WITHIN a partition: the producer's partitioner maps a key to a partition by hash (same key -> same partition ->
//! per-key order) and spreads null-key records round-robin; across partitions there is no order, which is what buys parallelism.
//!
//! STORAGE: a partition is split into SEGMENTS. Only the last (active) segment is written; old segments are immutable, so
//! RETENTION is "delete whole old files" (cheap) and COMPACTION rewrites closed segments keeping only the latest value per key
//! (a None value is a TOMBSTONE = delete). A SPARSE OFFSET INDEX (one entry per few records) is binary searched, then a short
//! scan finishes the lookup: small memory, near-O(log n) reads.
//!
//! DELIVERY: an idempotent producer tags batches with (producer id, sequence); the broker drops retried duplicates. Consumers in
//! a GROUP split partitions (each owned by exactly one member); progress is a COMMITTED OFFSET per (group, topic, partition).
//! Commit AFTER processing = at-least-once (a crash replays); commit BEFORE = at-most-once (a crash skips); at-least-once plus
//! an idempotent sink (dedupe by partition+offset, ideally atomically with the effect) = effectively-once.
//! REPLICATION: followers copy the leader; the HIGH WATERMARK is the smallest log end among in-sync replicas (ISR). Consumers
//! only see data below it, so anything a consumer saw survives a leader failover.
//!
//! COMMON USES: event sourcing and CDC pipelines, durable work queues, metrics/log aggregation, stream processing state
//! changelogs (compacted topics hold the latest state per key), and cross-service integration where consumers replay history.
//! Read: https://kafka.apache.org/documentation/#design ,
//! https://engineering.linkedin.com/distributed-systems/log-what-every-software-engineer-should-know-about-real-time-datas-unifying

// Reading order: the partition log first, then the topic and its producer, the consumer group, and replication. Each
// uses only the ones before it. The checks come last.
pub mod checks;
mod group; // assignors, the group's offsets, one poll in each delivery mode
mod log; // segments, the sparse index, retention and compaction
mod replication; // followers, the ISR and the high watermark
mod topic; // partitions, the partitioner and the idempotent producer

pub use group::{Assignment, Assignor, assign};
pub use log::{OutOfRange, PartitionLog};

/// The seeded generator (xorshift64). Every schedule, key, crash and retry draws from it.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

/// value None = tombstone. Keys/values are small ints so the checker can compare exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub offset: u64,
    pub ts: u64,
    pub key: Option<u32>,
    pub value: Option<u64>,
}
