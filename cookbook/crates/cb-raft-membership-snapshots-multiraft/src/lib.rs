//! RECIPE 4104 (database): Raft membership changes, snapshots and multi-Raft range sharding.
//! LEVEL: advanced
//! Use in: understanding how TiKV, CockroachDB and etcd change membership, compact logs and shard a keyspace over many Raft groups.   Run: cargo run --release -p cb-raft-membership-snapshots-multiraft
//!
//! WHAT: the parts of Raft that the paper's first half leaves out and every distributed SQL database depends on.
//! * Membership change by JOINT CONSENSUS (Ongaro's thesis, chapter 4): the cluster passes through `C(old,new)`, where every
//!   decision needs a majority of the old AND of the new voters, so two disjoint majorities can never exist. New nodes join
//!   first as LEARNERS (they receive the log but do not vote) so they cannot stall the cluster while they catch up.
//! * LOG COMPACTION and INSTALLSNAPSHOT: each replica snapshots its state machine and drops the log prefix; a follower too
//!   far behind receives the snapshot instead of entries.
//! * MULTI-RAFT: one machine (a store) hosts a Raft group per key range. A SPLIT is an ordinary log entry applied at one fixed
//!   position on every replica, so the keyspace is cut atomically; a range moves between machines by a membership change.
//! * Leader stickiness (a removed node cannot depose a healthy leader) and a rule that a blank replica never votes.
//! * `types.rs` messages, configurations and the range state machine; `node.rs` one replica; `cluster.rs` stores, a lossy
//!   network, crashes, partitions, a client and the invariant checker; `scenarios.rs` the experiments.
//!
//! Checked after EVERY event: at most one leader per term and range, committed entries identical on every replica, a new leader
//! holds every committed entry, logs that agree where they overlap, and replicas that applied the same prefix hold the same
//! data. Tests: a whole cluster replaced by joint changes; the schedule that gives two leaders when membership switches
//! straight to the new set (caught) and the same schedule under joint consensus (safe); a removed node deposing the leader
//! with stickiness off; a stale write refused after a split; a replica that missed a split; 40 seeded chaos runs with crashes,
//! partitions, drops, splits and membership changes, after which every acknowledged write must still be there.
//!
//! COMMON USES: CockroachDB and TiKV (one Raft group per range, splits, replica moves, learners, joint changes), etcd/raft,
//! YugabyteDB tablets, Kafka KRaft, Consul and Vault membership.
//! Read: Ongaro, "Consensus: Bridging Theory and Practice" (thesis, chapters 4 and 5) https://github.com/ongardie/dissertation ,
//! https://raft.github.io/raft.pdf , https://www.cockroachlabs.com/blog/scaling-raft/ ,
//! https://tikv.org/deep-dive/scalability/multi-raft/
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Reading order: types, node, cluster, scenarios.
pub mod cluster; // stores, network, faults, client, invariants
pub mod node; // one replica of one group
pub mod scenarios; // the experiments the binary and the tests run
pub mod types; // configurations, entries, messages, the range state machine
