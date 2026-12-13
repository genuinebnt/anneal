//! RECIPE 400 (distributed): Raft consensus in a deterministic simulation: elections, log replication, repair, crashes and partitions
//! LEVEL: advanced
//! Use in: building or reviewing a replicated state machine (config store, metadata service, lock service) or testing any consensus code.   Run: cargo run --release -p cb-raft-consensus

//!
//! WHAT: five Raft nodes (follower / candidate / leader) with terms, RequestVote, AppendEntries with the prev-index/prev-term
//! CONSISTENCY CHECK and log repair, a commit index that advances only when a majority has replicated an entry of the
//! CURRENT term, randomised election timeouts, heartbeats, PERSISTENT state (currentTerm, votedFor, log) that survives a
//! crash while everything else (role, commit index, applied state, leader bookkeeping) is lost and rebuilt, and a replicated
//! KV state machine. The whole cluster runs inside one thread: a simulated network (drop, delay, duplication, reordering by
//! random delay, partitions) and all timers are events in a time-ordered queue, and ALL randomness comes from a seeded
//! xorshift, so any failing schedule is reproduced exactly from its seed.
//! WHY: consensus bugs hide in rare interleavings (a vote lost here, a stale leader there). Real tests cannot reach them
//! reliably, a simulator can: it plays thousands of schedules in seconds and checks the paper's safety properties AFTER
//! EVERY SINGLE EVENT, not just at the end. This is deterministic simulation testing (FoundationDB, TigerBeetle, Jepsen).
//! HOW (the properties of Figure 3 in the paper):
//!  * Election safety: a node votes once per term (votedFor persisted BEFORE replying) and a leader needs a majority.
//!  * Log matching: AppendEntries carries (prevIndex, prevTerm); a follower refuses unless it has that entry, so "same
//!    index and term => same prefix" holds by induction. A refusal makes the leader back nextIndex up (with a hint of the
//!    follower's length) until logs agree; the follower then overwrites only CONFLICTING entries. Truncating on a match
//!    would let a delayed duplicate delete good entries.
//!  * Leader completeness: a candidate's log must be at least as up to date as the voter's (last term, then index).
//!  * State machine safety: entries are applied in order from the commit index.
//! A leader counts replicas only for entries of its OWN term (Figure 8): an old-term entry on a majority can still be
//! overwritten by a later leader, so old entries commit indirectly; hence each new leader appends a no-op at once.
//! Liveness needs randomised timeouts so one candidate usually wins before the others time out.
//! TEETH: the checker is only credible if it can fail, so a deliberately broken node (it grants votes without the up-to-date
//! check) is run through the same schedules and the invariant checker must catch it.
//! COMMON USES: etcd and the Kubernetes control plane, Consul, CockroachDB and TiKV (a Raft group per range), RethinkDB,
//! Kafka KRaft metadata quorum, HashiCorp Vault integrated storage, NATS JetStream; the hashicorp/raft and etcd-io/raft libraries.
//! Read: Ongaro and Ousterhout, "In Search of an Understandable Consensus Algorithm" (USENIX ATC 2014)
//! https://raft.github.io/raft.pdf , https://raft.github.io/ (visualisation, the full spec and the thesis)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: protocol (the data every node keeps and the messages they send), world (the seeded
// generator, the simulated network and the event queue's events), checker (the paper's safety properties, checked
// after every event), sim (the simulator: one event at a time, crashes and restarts), then raft (the Raft rules
// themselves: elections, replication, commit). The scenarios the binary runs live in `checks.rs`.
mod checker; // election safety, commit rules, state machine safety, leader completeness, log matching
mod protocol; // commands, log entries, messages, roles, persistent state and the node
mod raft; // step down, elections, becoming leader, AppendEntries on both sides, the commit rule
mod sim; // the event loop, the lossy network, timers, crash, restart and partitions
mod world; // the seeded xorshift, network settings, events, the trace macro and the counters

pub mod checks;

const N: usize = 5;
const MAJ: usize = N / 2 + 1;
const HEARTBEAT: u64 = 50;
const ELECT_MIN: u64 = 150;
const ELECT_SPAN: u64 = 150;
/// Entries per AppendEntries message: small so that catching up a far-behind follower takes several round trips.
const BATCH: usize = 8;
