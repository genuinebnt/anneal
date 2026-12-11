//! RECIPE 4117 (database): exactly-once stream processing and its sinks.
//! LEVEL: advanced
//! Use in: understanding what "exactly-once" means in Flink, Kafka Streams and Kafka transactions, why it needs a checkpoint, a replayable source
//! and a sink that cooperates, and what each sink strategy costs (visibility delay, retractions, duplicates).
//! Run: cargo run --release -p cb-exactly-once-streaming-sinks
//!
//! WHAT: one pipeline, simulated step by step, with crashes.
//! * `engine.rs`: replayable source partitions feeding a keyed running-sum operator through FIFO channels; checkpoint barriers with
//!   alignment; a durable checkpoint store; a sink with four strategies (`Mode`); crash injection at random or at chosen steps; recovery.
//! * `check.rs`: the checker that decides what the sink shows. It counts missing records, duplicated records, keys whose running sums
//!   are not those of any single order of the inputs, and *retractions* (values a reader saw that later changed).
//!
//! The tests run every mode through hundreds of random crash schedules and an exhaustive sweep that crashes a run at every step.
//!
//! COMMON USES: Apache Flink (checkpoints, `TwoPhaseCommitSinkFunction`, the Kafka exactly-once sink), Kafka transactions and
//! `read_committed`, Kafka Streams' `processing.guarantee=exactly_once`, Spark Structured Streaming's idempotent sinks, Debezium-to-warehouse
//! pipelines that upsert by primary key.
//! Read: https://nightlies.apache.org/flink/flink-docs-stable/docs/learn-flink/fault_tolerance/ ,
//! https://flink.apache.org/2018/02/28/an-overview-of-end-to-end-exactly-once-processing-in-apache-flink-with-apache-kafka-too/ ,
//! https://www.confluent.io/blog/transactions-apache-kafka/ and Carbone et al., "Lightweight Asynchronous Snapshots for Distributed
//! Dataflows" (arXiv 1506.08603)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod check;
pub mod engine;

/// A small deterministic generator (xorshift) so every run and every test is reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}
