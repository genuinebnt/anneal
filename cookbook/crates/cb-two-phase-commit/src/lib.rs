//! RECIPE 402 (distributed): atomic commit: two-phase commit with write-ahead logs, crash recovery, blocking, presumed abort/commit, and 3PC
//! LEVEL: advanced
//! Use in: understanding XA / distributed database transactions, and why modern systems layer 2PC over Paxos/Raft or use sagas instead.   Run: cargo run --release -p cb-two-phase-commit
//!
//! WHAT: ATOMIC COMMIT means every participant of a transaction commits or every one aborts. Two-phase commit (2PC):
//! phase 1 the coordinator asks everyone to PREPARE; a participant that can commit force-writes a PREPARED record to its
//! write-ahead log (WAL) and votes YES, which is a PROMISE it can no longer abort on its own; any NO (or silence) means
//! abort. Phase 2: the coordinator force-writes the decision (the COMMIT POINT) and tells everyone; participants
//! force-write it, apply it, acknowledge. The sim runs coordinator + 3 participants on a deterministic event queue
//! (seeded xorshift, lossy/duplicating network) with CRASH POINTS between every protocol step.
//! WHY the logs: a crash must never change a promise. A participant that crashed after voting YES comes back IN DOUBT: it
//! must keep the locks and ask (coordinator first, then peers); it may not guess. A coordinator that crashed before logging
//! a decision may abort on restart; one that logged COMMIT must re-send it until acknowledged.
//! BLOCKING: if the coordinator dies after the participants voted YES and before they learn the outcome, they cannot decide
//! alone: committing may contradict a (lost) abort, aborting may contradict a commit that another participant already
//! applied. They sit holding locks until the coordinator returns. Cooperative termination (ask the other participants)
//! only helps if somebody already knows the outcome or never voted; the demo shows both cases.
//! OPTIMISATIONS (log forces are the expensive part; the sim counts real forces and messages):
//!  * PRESUMED ABORT: no information about a transaction means "aborted". So aborts need no forced record at the
//!    coordinator, no acks and no participant force; abort is nearly free. Commits cost the same as basic 2PC.
//!  * PRESUMED COMMIT: no information means "committed". The coordinator force-writes a COLLECTING record before sending
//!    PREPARE (so a crash can be told apart from "committed and forgotten"), but commits need no acks and no forced commit
//!    record at participants. Commit is cheaper, abort slightly dearer. Used when most transactions commit.
//! 3PC (Skeen): adds a PRE-COMMIT phase so no participant can be in a state adjacent to both commit and abort; with timeouts
//! (uncertain => abort, pre-committed => commit) and a termination protocol it does not block when processes crash-stop
//! and the network is reliable. But a PARTITION lets the two sides take opposite decisions: it trades blocking for
//! atomicity violations, which is why real systems prefer Paxos Commit (consensus on the decision) or Spanner-style 2PC
//! over Paxos groups, where the coordinator state itself is replicated.
//! SAGAS (examples/distributed/saga_orchestrator.rs) drop atomicity and isolation: each step commits locally at once and
//! failures are undone by compensating actions, so nothing is ever locked across services (no blocking) but intermediate
//! states are visible. Use 2PC inside one database/cluster, sagas across independent services.
//! VERIFICATION: crash EVERY point of EVERY role (each of the three flavours, all-YES and one-NO), then 3000 random
//! schedules with loss, duplication and multiple crashes: atomicity is checked after every event and, once the system is
//! calm and everyone restarted, every participant must have decided.
//! COMMON USES: XA transactions (Java JTA, PostgreSQL PREPARE TRANSACTION, MySQL XA), Microsoft DTC, Google Spanner
//! and CockroachDB (2PC over replicated groups), Percolator-style systems, Kafka transactions (a coordinator log).
//! Read: Bernstein, Hadzilacos and Goodman, "Concurrency Control and Recovery in Database Systems", chapter 7
//! https://www.microsoft.com/en-us/research/people/philbe/book/ ; Gray and Lamport, "Consensus on Transaction Commit"
//! https://www.microsoft.com/en-us/research/publication/consensus-on-transaction-commit/ ; Mohan, Lindsay and Obermarck,
//! "Transaction Management in the R* Distributed Database Management System" (presumed abort/commit, ACM TODS 1986).
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Reading order: the log and the flavours first, then the simulation (its nodes and network, the coordinator, the
// participants, the driver), then the 3PC model. The checks come last.
pub mod checks;
mod log; // the decision, the three flavours, and the write-ahead log with its force count
mod sim; // 2PC on a deterministic event queue with crash points
mod three_pc; // 3PC's states, a crash-stop coordinator, and the termination protocol

pub use log::{Dec, Flavour};
pub use three_pc::{S3, terminate, three_pc};

/// The number of participants.
pub const NP: usize = 3; // participants are nodes 1..=NP, the coordinator is node 0
const VOTE_TIMEOUT: u64 = 400;
const RETRY: u64 = 100;

/// The seeded generator (xorshift64). The network, the votes, the crash plans and the restart delays draw from it.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..4).for_each(|_| {
            r.next();
        });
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
        (self.next() >> 11) % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}
