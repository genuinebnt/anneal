//! RECIPE 930 (distributed): deterministic simulation of an ABD atomic register, with a tape of choices and a shrinker
//! LEVEL: advanced
//! Use in: testing a replicated protocol by replaying it from one seed.   Run: cargo run --release -p cb-abd-register-simulation
//! COMMON USES: simulation testing of consensus and replication code, replaying and shrinking a failure.

//!
//! N replicas keep one value with a timestamp (counter, writer id). A write asks a majority for their timestamps, picks a larger
//! one and stores the value on a majority. A read asks a majority, takes the newest value and stores it back before returning.
//! Two rules that are easy to get wrong, each checked in `main`:
//! - A writer must never use one timestamp for two values, even after it gave up on a write. Without `last_counter`, seeds
//!   585801, 1312797, 1695322 and 1923836 are not linearizable.
//! - A 0 on the tape must mean "no fault", because the shrinker writes zeros and a replay reads 0 after the tape ends.
//!
//! LIMITS: it simulates a model, not shipping code. Clients never crash (a restarted writer would need `last_counter` saved,
//! or a new writer id). A crash loses only unfinished disk writes. Passing seeds are evidence, not proof.
//! Read: https://groups.csail.mit.edu/tds/papers/Attiya/JACM95.pdf

// The single file had two modules, `lin` (the checker) and `dst` (the simulator). `lin` is still one module. The
// simulator is now one module per part. Read them in this order: lin (a sequential model and the linearizability
// search), tape (every random choice as one entry of a tape), config (the planted bugs, the run's settings and the
// world drawn from the tape), sim (messages, events, replicas, clients and the network), client (the two phases of a
// read and a write), events (what each event does, and the replica's side), run (one run from a tape, and the
// verdict), then shrink (editing a failing tape down). The checks the binary runs are in `checks.rs`.
mod client; // start an operation, broadcast a phase, collect a majority, pick a timestamp, finish
mod config; // the planted bugs, the configuration and the world a run draws from its tape
mod events; // client steps, deliveries, finished disk writes, timeouts and resends, crashes, partitions
mod run; // one run from a tape, a run from a seed, the verdict and `fails`
mod shrink; // delete stretches, zero stretches, lower single choices, while the run still fails
mod sim; // timestamps, messages, events, replicas, clients, the run's record and the network
mod tape; // the tape of choices: record a fresh run, replay an edited one, 0 after the end

pub mod checks;
pub mod lin;

pub use config::{Bugs, Config};
pub use run::{fails, run, run_seed, verdict};
pub use sim::Run;
pub use tape::Tape;
