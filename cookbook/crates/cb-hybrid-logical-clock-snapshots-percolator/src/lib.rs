//! RECIPE 856 (database): transactions without a classic 2PC coordinator: PERCOLATOR (client-driven snapshot isolation) and CALVIN (deterministic ordering)
//! LEVEL: advanced
//! Use in: cross-row / cross-shard transactions on a store that only has single-row atomicity, or replicated databases that want no commit protocol.   Run: cargo run --release -p cb-hybrid-logical-clock-snapshots-percolator
//!
//! `two_phase_commit` shows 2PC's weakness: the coordinator's decision lives in ITS log, and participants block while it is
//! down. Both designs here remove that blocking party in opposite ways.
//! PERCOLATOR (Google; the model behind TiDB / TiKV transactions). The store offers only atomic SINGLE-ROW read-modify-write.
//! Each key has three columns: DATA[start_ts] = value, LOCK = {start_ts, primary key, expiry}, WRITE[commit_ts] = pointer to
//! a start_ts. A TIMESTAMP ORACLE hands out increasing numbers. The CLIENT drives:
//!   1. start_ts from the oracle; read at that snapshot: the newest WRITE record with commit_ts < start_ts names the DATA version.
//!      A lock with lock.start_ts < start_ts may belong to a transaction that committed before we started: it must be RESOLVED.
//!   2. PREWRITE, one row at a time, the PRIMARY first: abort if there is a WRITE record at commit_ts >= start_ts (somebody
//!      committed after our snapshot: first committer wins) or any lock; else put DATA[start_ts] and the lock.
//!   3. commit_ts from the oracle; COMMIT THE PRIMARY: only if our lock is still there, write WRITE[commit_ts] and drop the lock.
//!      That one row transaction is THE commit point of the whole distributed transaction.
//!   4. Commit the secondaries (could be asynchronous: the outcome is already decided).
//! CRASH RECOVERY is lazy and needs no coordinator: whoever meets a stale lock looks at the PRIMARY. Still locked and expired:
//! roll the primary back first (that decides ABORT), then clean up. A WRITE record for this start_ts: committed, ROLL FORWARD.
//! Anything else: rolled back. A rollback leaves a ROLLBACK record on the primary (as TiKV does; the paper does not need it
//! with its assumptions) so the fate stays readable and a late prewrite of the primary cannot bring the transaction back.
//! The lock expiry (TTL) is only a LIVENESS guess: a client that is merely paused gets rolled back, then finds its primary lock
//! gone and must abort. Safety never depends on the guess being right.
//! SNAPSHOT ISOLATION is not serializability: two transactions that each read both rows and write DIFFERENT rows both commit
//! (write skew). It is demonstrated below.
//! CALVIN (Thomson et al.). Agree on the ORDER of transaction requests before executing them: a SEQUENCER cuts epochs and
//! logs each batch (replicated; that is the only agreement). Every replica runs a DETERMINISTIC LOCK MANAGER: lock requests are
//! queued strictly in sequence order, so a transaction runs once nothing earlier conflicts with it. Threads may then run ready
//! transactions in any order and every replica still reaches the same state, with no vote and no deadlock. A replica that
//! crashes replays the input log from a checkpoint. Price: read/write sets must be declared up front. For DEPENDENT
//! transactions ("pay whoever this index row points to") OLLP does a reconnaissance read, declares the predicted set, and
//! deterministically aborts and resubmits if the index changed before execution.
//! TIMESTAMPS: Percolator uses a central oracle. Replacing it with HYBRID LOGICAL CLOCKS (see `vector_clocks_hlc`) removes the
//! round trip but creates an UNCERTAINTY window between nodes' clocks that reads must wait out or retry (not modelled here).
//! VERIFICATION: 2000 random schedules per system. Percolator: interleaved transfer clients that may CRASH or PAUSE between any
//! two RPCs, plus read-only audits; a systematic sweep crashes one transfer after every step; a post-hoc oracle checks every
//! read against the committed history, checks first-committer-wins, conservation of money and that recovery leaves no lock
//! and no orphaned data. Three injected protocol bugs must be caught. Calvin: three replicas with different thread schedules
//! (one crashes and replays) must match each other and a serial execution in sequence order.
//! COMMON USES: TiDB/TiKV (Percolator-style, with additions), Google Percolator's incremental indexing; FaunaDB described a
//! Calvin-inspired design, and deterministic execution reappears in many replicated state machines and blockchains.
//! Read: https://research.google/pubs/large-scale-incremental-processing-using-distributed-transactions-and-notifications/
//! (Peng, Dabek, "Large-scale Incremental Processing Using Distributed Transactions and Notifications"),
//! https://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf (Thomson et al., "Calvin: Fast Distributed Transactions
//! for Partitioned Database Systems").
//!
//! TRY NEXT:
//!   - [S] Set TTL to 1 and then to 500: predict the abort rate and the number of rollbacks of live (paused) clients, then measure.
//!   - [S] Remove the Rollback record in `resolve` and find out which check (if any) fails. What assumption about message delays does that hide?
//!   - [M] Make secondaries commit asynchronously: queue them and let other readers roll forward. Does any invariant change?
//!   - [M] Add `select for update` (lock without write) to Percolator and show it prevents the write skew demo.
//!   - [A] PROJECT: run the Calvin sequencer through `raft_consensus` and the replicas under the `deterministic_simulation_testing` fault plan.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Reading order: Percolator first (the store, the client, the random schedule, the oracle), then Calvin (the
// procedures, the lock manager, the sequencer, the replicas), then the checks. The two halves share only the types
// below and the starting balance; they never call each other.
mod calvin; // deterministic ordering: sequence first, then execute the same way everywhere
pub mod checks;
mod percolator; // client-driven snapshot isolation on single-row atomicity

pub use calvin::{Db, Outcome, Request, execute, initial_db};
pub use percolator::{Bug, Lock, PRun, Store, run_percolator, verify_percolator};

/// A timestamp from the oracle.
pub type Ts = u64;
/// A row (an account) in the store.
pub type Key = u32;

/// The balance every account starts with, in both systems.
pub const INITIAL: i64 = 100;

/// The seeded generator (xorshift64). The schedules, the sequencer and the replicas' "thread scheduler" draw from it.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pm(&mut self, p: u64) -> bool {
        self.below(1000) < p
    }
}
