//! RECIPE 401 (distributed): Paxos: single-decree safety under chaos, dueling-proposer livelock, and Multi-Paxos replicated log
//! LEVEL: advanced
//! Use in: understanding the consensus core behind Chubby, Spanner, Cassandra lightweight transactions, Raft and most replicated logs.   Run: cargo run --release -p cb-paxos-basic-and-multi

//!
//! WHAT: PART 1, single-decree Paxos: proposers, acceptors (persistent `promised` and `accepted`) and learners exchanging
//! Prepare/Promise/Accept/Accepted over a simulated network that drops, duplicates, delays and reorders messages.
//! PART 2, Multi-Paxos: one stable leader runs phase 1 ONCE for every future log slot, then each client command costs a
//! single round trip (phase 2). A new leader recovers whatever may have been chosen, fills holes with NO-OPs, and
//! replicas end with identical logs. Both parts run inside one deterministic event queue with a seeded xorshift RNG.
//! WHY: Paxos is the proof that agreement is possible with crash faults, lost messages and no timing assumptions for SAFETY.
//! HOW (single decree): a ballot is (round, proposer id), totally ordered and unique per proposer. Phase 1: the proposer
//! asks a majority to PROMISE not to accept lower ballots and to report what they already accepted. If any acceptor reports
//! an accepted value, the proposer MUST propose the value with the highest accepted ballot (its own value is only used if
//! nobody reports one): this single rule is the heart of Paxos. Phase 2: it asks the acceptors to accept; a value is CHOSEN
//! when a majority accepted the same (ballot, value). Why safe: two majorities intersect, so a later ballot's phase 1 always
//! sees the chosen value and re-proposes it. The acceptor's state must be on stable storage before replying: an acceptor
//! with amnesia can promise twice or forget an accepted value, and then two values can be chosen (demonstrated below). A proposer's
//! round counter is persisted too, so a ballot is never reused.
//! LIVENESS: safety never depends on timing, progress does. Two proposers can duel forever: A prepares at b1, B prepares at
//! b2 > b1 (A's accept is rejected), A prepares at b3 (B's accept is rejected), and so on. Fixes: randomised exponential
//! back-off, or a distinguished proposer (leader) so duels are rare.
//! FLP: Fischer, Lynch and Paterson proved (1985) that no deterministic protocol can guarantee consensus in an asynchronous
//! system if even one process may crash, because a slow process cannot be told apart from a dead one, so an adversarial
//! schedule can keep the system undecided forever. Paxos does not contradict this: it sacrifices guaranteed termination, never
//! agreement. Dueling proposers are the schedule FLP says must exist; timeouts and randomness buy LIVENESS only.
//! PAXOS vs RAFT: Raft is Multi-Paxos with extra constraints that make it easier to reason about. Raft logs have no holes
//! (an entry is accepted only after its predecessor matches) and the leader must have the most up-to-date log, so data
//! flows only leader to follower and there is no gap filling. Paxos accepts slots independently and out of order and any
//! replica can win phase 1, then must RECOVER values from the promises and plug holes with no-ops. Paxos leaders may commit
//! older-ballot values by re-proposing them with their own ballot; Raft instead commits older entries indirectly.
//! COMMON USES: Google Chubby and Spanner (Multi-Paxos per tablet), Apache Cassandra lightweight transactions (single-decree
//! Paxos per key), Microsoft Azure Storage and Autopilot, Amazon DynamoDB leader election, Apache ZooKeeper's ZAB (a close
//! cousin), Raft (etcd, Consul) as the simplified descendant, and Mencius/EPaxos as variants.
//! See also examples/distributed/raft_consensus.rs (Multi-Paxos without holes) and saga_orchestrator.rs (availability over agreement).
//! Read: Lamport, "Paxos Made Simple" https://lamport.azurewebsites.net/pubs/paxos-simple.pdf ; Fischer, Lynch and Paterson,
//! "Impossibility of Distributed Consensus with One Faulty Process" https://groups.csail.mit.edu/tds/papers/Lynch/jacm85.pdf ;
//! Van Renesse and Altinbuken, "Paxos Made Moderately Complex" (ACM Computing Surveys 2015)
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: sched (the seeded generator, the lossy wire and the event queue both parts share),
// roles (single-decree Paxos: acceptors, learners and proposers), single (part 1's simulation and its safety
// checker), then multi (part 2: Multi-Paxos with one stable leader, recovery and no-op hole filling). The scenarios the
// binary runs live in `checks.rs`.
mod multi; // Multi-Paxos replicas, phase 1 once for all slots, phase 2 per command, recovery, the per-slot checker
mod roles; // ballots in messages, the acceptor and learner state machines, proposer state, retry policies
mod sched; // the seeded xorshift, network settings (LOSSY, CALM) and the generic event queue Sched<E>
mod single; // part 1's simulation: proposers, acceptors and learners on one queue, checked after every event

pub mod checks;

type Ballot = u64;
type Val = u32;
const NOOP: Val = 0;
const BALLOT_BITS: u32 = 4;
fn ballot(round: u64, id: usize) -> Ballot {
    (round << BALLOT_BITS) | id as u64
}
fn round_of(b: Ballot) -> u64 {
    b >> BALLOT_BITS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballots_order_by_round_first_and_are_unique_per_proposer() {
        assert!(ballot(2, 0) > ballot(1, 7));
        assert!(ballot(3, 1) > ballot(3, 0));
        assert_ne!(ballot(5, 1), ballot(5, 2));
        assert_eq!(round_of(ballot(9, 3)), 9);
    }
}
