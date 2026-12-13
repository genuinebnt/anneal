//! RECIPE 4114 (database): Calvin, deterministic transactions without two-phase commit.
//! LEVEL: advanced
//! Use in: understanding why FaunaDB, the Calvin-derived parts of other systems, and every "order first, then execute" design can
//! replicate and scale out without a commit protocol, and what the price is (declared read and write sets, no interactive transactions).
//! Run: cargo run --release -p cb-calvin-deterministic-transactions
//!
//! WHAT: a three-layer Calvin, in one process.
//! * `txn.rs`: transactions as stored procedures with declared read and write sets, `run_proc` (a pure function of the values read),
//!   and `serial_execute`, the oracle every test compares against.
//! * `locks.rs`: the lock manager: per-key FIFO queues of shared and exclusive requests, grants by queue position, release that hands
//!   the lock to the next waiters.
//! * `replica.rs`: a replica of P partitions and its scheduler. It requests every lock of every transaction in log order, runs whichever
//!   transaction is ready (the order among ready ones is random), and counts the messages a distributed run would send. `Admission`
//!   also offers the two wrong ways to request locks, to show what determinism is made of.
//! * `cluster.rs`: sequencers that collect transactions per epoch and merge them into the global log; replicas catch up epoch by epoch.
//!
//! The tests check every replica against a serial run of the log, over random workloads, partition counts and schedules, and show that
//! the wrong admission orders diverge or deadlock.
//!
//! COMMON USES: FaunaDB, the Calvin paper's prototype, deterministic databases (H-Store lineage, BOHM, Aria), and the "sequence, then
//! apply" design of log-based systems such as state machine replication.
//! Read: https://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf (Thomson et al., "Calvin: Fast Distributed Transactions
//! for Partitioned Database Systems", SIGMOD 2012) and https://fauna.com/blog/introduction-to-transaction-isolation-levels
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod cluster;
pub mod locks;
pub mod replica;
pub mod txn;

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
