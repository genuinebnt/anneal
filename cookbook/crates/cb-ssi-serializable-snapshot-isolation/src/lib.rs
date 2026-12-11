//! RECIPE 4101 (database): serializable snapshot isolation (SSI) and an Elle-style isolation anomaly checker.
//! LEVEL: advanced
//! Use in: understanding PostgreSQL SERIALIZABLE, CockroachDB and FoundationDB-style isolation, and testing any database's claims.   Run: cargo run --release -p cb-ssi-serializable-snapshot-isolation
//!
//! WHAT: snapshot isolation (SI) is what most "REPEATABLE READ" levels really give: fast, no read locks, but it allows WRITE
//! SKEW (two transactions each read what the other writes, both commit, and the invariant they each checked is broken).
//! SSI (Cahill, Rohm and Fekete, SIGMOD 2008; PostgreSQL 9.1 by Ports and Grittner, VLDB 2012) makes SI serializable by watching
//! for the one shape that every SI anomaly contains: two consecutive read-write antidependencies `T1 -rw-> T2 -rw-> T3` where
//! T3 commits first. It tracks those edges with SIREAD marks (reads, and ranges so that phantoms count) and aborts a transaction
//! in such a structure. It never blocks readers, and it aborts some transactions that would have been fine (false positives).
//! * `engine.rs`: an MVCC store with READ COMMITTED, SNAPSHOT and SERIALIZABLE modes and the dangerous-structure rule.
//! * `elle.rs`: the checker. It sees only what clients observed (lists they read, values they appended), infers each key's
//!   version order from the lists, builds the ww / wr / rw dependency graph and names the cycles: G0, G1a, G1b, G1c, G-single,
//!   G2. This is how Jepsen's Elle finds isolation bugs in real databases without trusting their logs.
//! * `serial.rs`: a brute-force "is there any serial order?" referee, used to check the checker itself on small histories.
//! * `sim.rs`: seeded clients stepped in random interleavings.
//!
//! Checked: hand-built histories for every anomaly name; the classic write-skew, read-only-anomaly and phantom schedules on the
//! engine (SI commits them, SSI aborts one transaction); 400 seeded random runs per mode in which READ COMMITTED shows read skew
//! (G-single), SI shows only G2, and SSI shows NOTHING, every run; and the checker agrees with brute-force serializability on
//! small histories in both directions (valid exactly when some serial order exists).
//!
//! COMMON USES: PostgreSQL `SERIALIZABLE`, CockroachDB (serializable by default), FoundationDB, Jepsen/Elle test suites,
//! reasoning about "why did my REPEATABLE READ transaction break the invariant".
//! Read: https://dl.acm.org/doi/10.1145/1376616.1376690 (Cahill et al., Serializable Isolation for Snapshot Databases),
//! https://arxiv.org/abs/2003.10554 (Elle) and https://www.postgresql.org/docs/current/transaction-iso.html

// Reading order: history, engine, elle, serial, sim.
pub mod elle; // dependency-graph checker
pub mod engine; // MVCC + SSI
pub mod history; // what clients observed
pub mod serial; // brute-force referee
pub mod sim; // seeded workload

pub use elle::{Anomaly, Report, check};
pub use engine::{Abort, Db, Mode, Stats, Status};
pub use history::{Key, Op, TxId, TxnRecord, Val};
