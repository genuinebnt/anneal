//! RECIPE 853 (distributed): deterministic simulation testing (FoundationDB / TigerBeetle style): a Raft KV store in one thread with simulated time, network and disk
//! LEVEL: advanced
//! Use in: testing any distributed or concurrent system (databases, consensus, queues, schedulers) by replaying whole clusters from one seed; debugging "it failed once in CI".   Run: cargo run --release -p cb-deterministic-simulation-testing

//!
//! THE IDEA: real distributed bugs need rare interleavings (a crash between an ack and an fsync, a partition that heals at the
//! wrong moment). Testing on real machines finds them rarely and cannot reproduce them. Instead run the WHOLE cluster inside ONE
//! thread: no real clock, no real network, no real disk. Time is a counter, the network is an event queue, the disk is a struct.
//! Every source of nondeterminism comes from ONE seeded RNG, so `seed -> exactly the same execution`, bit for bit. A failure is
//! then a number you can replay under a debugger, and you can run millions of seeds overnight (compressed time: a simulated
//! hour costs milliseconds). FoundationDB and TigerBeetle (the VOPR) test this way; Antithesis sells it as a hypervisor.
//! THE SYSTEM UNDER TEST: a compact Raft (3 nodes): terms, randomized election timeouts, RequestVote with the log up-to-date
//! rule, AppendEntries with consistency check and conflict truncation, commit only for current-term entries, a leader no-op,
//! client sessions deduplicated by op id, and a linearizable KV where every read goes THROUGH the log.
//! THE SIMULATED WORLD: network messages are delayed 1-4 ticks (so reordered), dropped, duplicated, and cut by PARTITIONS;
//! the disk accepts a write that completes later (fsync takes time and can FAIL, which the node treats as fatal: crash and
//! restart from what is durable), a crash loses unsynced writes and may leave a TORN write: a valid prefix of an in-flight
//! append. Nodes only answer after their own state is durable ("persist, then reply" via a deferred outbox keyed by fsync ticket).
//! BUGGIFY: code sprinkled with `if buggify(p)` hooks that, only in simulation, widen race windows (slow fsync, delay spikes,
//! crash right after sending an ack). Real systems do this too (FoundationDB's BUGGIFY macro).
//! FAULT PLAN = EXTERNAL EVENTS (crashes, partitions, heals, client operations) generated from the seed as an explicit list, so a
//! failing plan can be SHRUNK by delta debugging (drop chunks of events while it still fails) to a handful of events.
//! CHECKS (all online, plus a post-hoc one): election safety (one leader per term), state-machine safety (no two different
//! entries committed at an index), LEADER COMPLETENESS (a new leader holds every entry ever committed: "no committed entry
//! lost"), LOG MATCHING (same term at an index implies identical prefixes), a WGL-style LINEARIZABILITY CHECKER over the recorded
//! client history (ops that timed out are 'maybe happened'), and liveness after healing (a final probe write completes and
//! all replicas converge).
//! A LIVENESS CHECK NEEDS A FAULT-FREE PHASE AND NO CLIENT POLICY INSIDE IT: after T_END every injected fault (drops, fsync
//! failures, buggify) is off, and the probe retries until T_STOP. A bounded-retry probe measures the client's patience, not the
//! cluster; the only deadline is T_STOP.
//! LIMITS: log matching is checked every 20 ticks, not after every event. Passing seeds are evidence, not proof. Removing
//! a plan event also shifts later random draws, because one generator drives the whole world.
//! INJECTED BUGS: `AckBeforeFsync` (a follower acknowledges AppendEntries before its disk write is durable: a majority "commits"
//! an entry that evaporates when the follower crashes) and `StaleLeaderRead` (a leader answers GETs from local state without
//! going through the log, so a partitioned old leader serves stale values). The simulator must find each within a seed budget,
//! name the smallest failing seed, replay it identically, and shrink its schedule until no single event can be removed. The correct system must pass 2000 seeds.
//! COMMON USES: FoundationDB (the original, Will Wilson's talk), TigerBeetle VOPR, Antithesis, Dropbox Nucleus (CanopyCheck),
//! Rust: `turmoil`, `madsim`, `shuttle` (thread schedules), loom (memory model), Jepsen for the black-box counterpart.
//! Read: "Testing Distributed Systems w/ Deterministic Simulation" (Will Wilson, Strange Loop 2014) and the FoundationDB paper
//! "FoundationDB: A Distributed Unbundled Transactional Key Value Store" (SIGMOD 2021) both cited by title only (URLs not
//! checked); the Raft paper "In Search of an Understandable Consensus Algorithm" (Ongaro, Ousterhout); "Testing Linearizability" (Wing & Gong).
//!
//! TRY NEXT:
//!   - [S] Change `AckBeforeFsync` so the follower acks before fsync only for the FIRST entry of a batch: how many more seeds are needed to find the bug? Predict, then measure.
//!   - [S] Lower the fsync delay buggify from +15 to +1 ticks (`persist`) and see how the detection rate of `AckBeforeFsync` drops: which ingredient (window width vs crash timing) matters more?
//!   - [M] Add a third injected bug: do not persist `voted_for` before replying to RequestVote. Which invariant catches it and how many seeds does it need?
//!   - [M] Make the shrinker also reduce numeric parameters (partition duration, crash `down_for`), not just drop events, and compare final plan sizes.
//!   - [A] PROJECT: port the sim loop to run `linearizability_checker`'s model against a different system: take `raft_consensus` or `quorum_replication_dynamo` as the system under test and reuse this fault plan generator.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order. plan (the seed's generator and the fault plan), state (what a node, a client and a
// report hold), sim (the simulator's core: the event queue, the trace hash, buggify), disk (the network and the disk:
// fsync tickets, torn writes, crash and restart), raft (elections, replication and commit), handlers (every message a
// node receives), clients (retries and the recorded history), event_loop (the main loop, the external events and the
// invariants), linearizability (the checker over the history), then driver (one run, the shrinker, the bug hunt).
// The checks the binary runs are in `checks.rs`.
mod clients; // client sends, timeouts, replies and the history the checker reads
mod disk; // the faulty network, fsync tickets and "persist, then reply", torn writes, crash and restart
mod driver; // run one seed, shrink a failing plan, describe a plan, hunt for failing seeds
mod event_loop; // log matching, external events, the main loop, liveness
mod handlers; // RequestVote, VoteResp, AppendEntries (with the AckBeforeFsync bug), AppendResp, client requests
mod linearizability; // a Wing and Gong style search per key over the client history
mod plan; // the seeded xorshift and the fault plan (client ops, crashes, partitions, heals)
mod raft; // follower, election timer, ticks, elections, becoming leader, send_append, commit and apply
mod sim; // the simulator: the event queue, the trace hash, buggify and the first violation
mod state; // log entries, the durable state, messages, events, nodes, clients and the report

pub mod checks;

const N: usize = 3;
const T_END: u64 = 600; // the plan (crashes, partitions, client ops) ends before this; at T_END all random fault injection stops
const T_STOP: u64 = 1400;
const NONE: usize = usize::MAX;
const PROBE: usize = 9999; // op id of the post-heal liveness write
const PROBE_AT: u64 = T_END + 150;
const CLIENT_ATTEMPTS: u32 = 14; // ordinary clients give up after this; the probe never does

#[derive(Clone, Copy, PartialEq, Debug)]
enum Variant {
    Correct,
    AckBeforeFsync,
    StaleLeaderRead,
}
