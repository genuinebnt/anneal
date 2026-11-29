//! Single-decree Paxos, the roles. Addresses 0..NA are acceptors, then proposers, then learners. The acceptor keeps
//! `promised` and `accepted` on stable storage; a learner counts acceptances per ballot until a majority agrees.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Ballot, Val};

pub(crate) const NA: usize = 5; // acceptors are addresses 0..NA
pub(crate) const NP: usize = 3; // proposers NA..NA+NP
pub(crate) const NL: usize = 2; // learners after that
pub(crate) const MAJ: usize = NA / 2 + 1;
pub(crate) fn prop_addr(p: usize) -> usize {
    NA + p
}
pub(crate) fn learner_addr(l: usize) -> usize {
    NA + NP + l
}

#[derive(Clone, Debug)]
pub(crate) enum Msg {
    Prepare(Ballot),
    Promise {
        b: Ballot,
        acc: Option<(Ballot, Val)>,
    },
    Nack {
        b: Ballot,
        promised: Ballot,
    },
    Accept(Ballot, Val),
    Accepted {
        b: Ballot,
        v: Val,
    },
}

#[derive(Default)]
pub(crate) struct Acceptor {
    pub(crate) up: bool,
    pub(crate) promised: Ballot,
    pub(crate) accepted: Option<(Ballot, Val)>,
}

impl Acceptor {
    pub(crate) fn on_prepare(&mut self, b: Ballot) -> Msg {
        if b > self.promised {
            self.promised = b;
            Msg::Promise {
                b,
                acc: self.accepted,
            }
        } else {
            Msg::Nack {
                b,
                promised: self.promised,
            }
        }
    }
    pub(crate) fn on_accept(&mut self, b: Ballot, v: Val) -> Msg {
        if b >= self.promised {
            self.promised = b;
            self.accepted = Some((b, v));
            Msg::Accepted { b, v }
        } else {
            Msg::Nack {
                b,
                promised: self.promised,
            }
        }
    }
}

/// Learns a value once a majority of acceptors reported the same ballot. Used by learners and proposers alike.
#[derive(Default)]
pub(crate) struct Learner {
    tally: BTreeMap<Ballot, (Val, BTreeSet<usize>)>,
    pub(crate) chosen: Option<Val>,
}

impl Learner {
    pub(crate) fn on_accepted(&mut self, acc: usize, b: Ballot, v: Val) {
        let e = self.tally.entry(b).or_insert((v, BTreeSet::new()));
        e.1.insert(acc);
        self.chosen = if e.1.len() >= MAJ {
            Some(e.0)
        } else {
            self.chosen
        };
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Policy {
    Eager,
    Backoff,
    Leader,
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum Phase {
    Idle,
    Preparing,
    Proposing,
}

pub(crate) struct Proposer {
    pub(crate) up: bool,
    pub(crate) own: Val,
    /// PERSISTENT: highest round used or seen, so a restarted proposer never reuses a ballot.
    pub(crate) round_hi: u64,
    pub(crate) ballot: Ballot,
    pub(crate) phase: Phase,
    pub(crate) promises: BTreeMap<usize, Option<(Ballot, Val)>>,
    pub(crate) epoch: u64,
    pub(crate) tries: u32,
    pub(crate) learner: Learner,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ballot;

    #[test]
    fn an_acceptor_promises_only_higher_ballots_and_reports_what_it_accepted() {
        let mut a = Acceptor::default();
        assert!(matches!(
            a.on_prepare(ballot(1, 0)),
            Msg::Promise { acc: None, .. }
        ));
        assert!(matches!(
            a.on_accept(ballot(1, 0), 7),
            Msg::Accepted { v: 7, .. }
        ));
        assert!(
            matches!(a.on_prepare(ballot(1, 0)), Msg::Nack { .. }),
            "the same ballot twice is refused"
        );
        match a.on_prepare(ballot(2, 1)) {
            Msg::Promise { acc, .. } => assert_eq!(acc, Some((ballot(1, 0), 7))),
            other => panic!("expected a promise, got {other:?}"),
        }
        assert!(
            matches!(a.on_accept(ballot(1, 0), 8), Msg::Nack { .. }),
            "below the promise"
        );
    }

    #[test]
    fn a_learner_decides_only_when_a_majority_accepted_the_same_ballot() {
        let mut l = Learner::default();
        l.on_accepted(0, ballot(1, 0), 5);
        l.on_accepted(1, ballot(1, 0), 5);
        l.on_accepted(2, ballot(2, 1), 5); // a different ballot does not add to the tally
        assert_eq!(l.chosen, None);
        l.on_accepted(2, ballot(1, 0), 5);
        assert_eq!(l.chosen, Some(5));
    }
}
