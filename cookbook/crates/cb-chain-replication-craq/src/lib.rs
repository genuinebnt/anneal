//! RECIPE 4115 (database): chain replication and CRAQ, strongly consistent replication with reads from every replica.
//! LEVEL: advanced
//! Use in: understanding why a log of replicas arranged in a line gives linearizable storage with simple recovery, how CRAQ lets every node
//! serve reads without giving that up, and how to test a replication protocol with a history checker instead of examples.
//! Run: cargo run --release -p cb-chain-replication-craq
//!
//! WHAT: a message-level simulation of one chain.
//! * `cluster.rs`: nodes with per-key version lists, per-link FIFO message queues delivered in a random order, a master that reconfigures the
//!   chain on failure and join, and three read modes: `Classic` (tail only), `Craq` (any node, version query when dirty) and `DirtyLocal`
//!   (any node, no query: the wrong design, kept to show what the query is for).
//! * `check.rs`: a Wing-and-Gong linearizability checker for single-register histories, which accepts incomplete writes as "may or may not
//!   have happened".
//!
//! The tests run random workloads with random failures and joins under all three modes and check every history.
//!
//! COMMON USES: CRAQ (Terrace and Freedman), Microsoft's FAWN-KV and Azure Storage's stream layer lineage, Hibari, ChainReaction, Corfu-style
//! logs and the replication behind several object stores.
//! Read: https://www.usenix.org/legacy/event/usenix09/tech/full_papers/terrace/terrace.pdf (Terrace and Freedman, "Object Storage on
//! CRAQ", USENIX ATC 2009) and https://www.cs.cornell.edu/home/rvr/papers/osdi04.pdf (van Renesse and Schneider, "Chain Replication for
//! Supporting High Throughput and Availability", OSDI 2004)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod check;
pub mod cluster;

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
