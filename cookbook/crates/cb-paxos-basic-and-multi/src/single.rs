//! Part 1's simulation: three proposers, five acceptors and two learners on one event queue, with crashes, restarts and
//! a calm phase. After every event the checker replays every accept ever made and asserts that at most one value is
//! ever chosen, that it never changes, and that every learner agrees with it.

use std::collections::BTreeMap;

use crate::roles::{
    Acceptor, Learner, MAJ, Msg, NA, NL, NP, Phase, Policy, Proposer, learner_addr, prop_addr,
};
use crate::sched::{CALM, Net, Sched};
use crate::{Ballot, Val, ballot, round_of};

pub(crate) enum Ev {
    Msg { from: usize, to: usize, m: Msg },
    Timer { p: usize, epoch: u64 },
    Start(usize),
    Crash(usize),
    Restart(usize),
    Calm,
}

/// Global observer: every accept ever done by any acceptor, so it can tell when a value became CHOSEN.
pub(crate) struct Check1 {
    tally: BTreeMap<Ballot, BTreeMap<usize, Val>>,
    pub(crate) chosen: Option<Val>,
    seen: usize,
}

pub(crate) struct Single {
    pub(crate) s: Sched<Ev>,
    acc: Vec<Acceptor>,
    pub(crate) props: Vec<Proposer>,
    learners: Vec<Learner>,
    policy: Policy,
    pub(crate) amnesia: bool,
    accept_log: Vec<(usize, Ballot, Val)>,
    pub(crate) chk: Check1,
    pub(crate) ballots_started: u64,
    pub(crate) decided_at: u64,
}

impl Single {
    pub(crate) fn new(seed: u64, net: Net, policy: Policy) -> Single {
        let acc = (0..NA)
            .map(|_| Acceptor {
                up: true,
                ..Default::default()
            })
            .collect();
        let props = (0..NP)
            .map(|p| Proposer {
                up: true,
                own: 100 + p as Val,
                round_hi: 0,
                ballot: 0,
                phase: Phase::Idle,
                promises: BTreeMap::new(),
                epoch: 0,
                tries: 0,
                learner: Learner::default(),
            })
            .collect();
        let learners = (0..NL).map(|_| Learner::default()).collect();
        let chk = Check1 {
            tally: BTreeMap::new(),
            chosen: None,
            seen: 0,
        };
        Single {
            s: Sched::new(seed, net),
            acc,
            props,
            learners,
            policy,
            amnesia: false,
            accept_log: vec![],
            chk,
            ballots_started: 0,
            decided_at: 0,
        }
    }

    fn retry_delay(&mut self, p: usize) -> u64 {
        match self.policy {
            Policy::Backoff => 60 + self.s.rng.below(40 << self.props[p].tries.min(4)),
            _ => 80,
        }
    }

    fn begin_round(&mut self, p: usize) {
        let delay = self.retry_delay(p);
        let pr = &mut self.props[p];
        pr.round_hi += 1;
        pr.ballot = ballot(pr.round_hi, p);
        pr.phase = Phase::Preparing;
        pr.promises.clear();
        pr.tries += 1;
        pr.epoch += 1;
        let (b, epoch) = (pr.ballot, pr.epoch);
        self.ballots_started += 1;
        self.s.at(self.s.now + delay, Ev::Timer { p, epoch });
        for a in 0..NA {
            self.send(prop_addr(p), a, Msg::Prepare(b));
        }
    }

    fn send(&mut self, from: usize, to: usize, m: Msg) {
        self.s.transmit(from, to, || Ev::Msg {
            from,
            to,
            m: m.clone(),
        });
    }

    fn step(&mut self, limit: u64) -> Result<bool, String> {
        let Some(ev) = self.s.pop_until(limit) else {
            return Ok(false);
        };
        match ev {
            Ev::Msg { from, to, m } => self.deliver(from, to, m),
            Ev::Timer { p, epoch } => {
                let pr = &self.props[p];
                if pr.up && pr.epoch == epoch && pr.learner.chosen.is_none() {
                    self.begin_round(p);
                }
            }
            Ev::Start(p) => {
                let pr = &self.props[p];
                if pr.up && pr.phase == Phase::Idle && pr.learner.chosen.is_none() {
                    self.begin_round(p);
                }
            }
            Ev::Crash(a) if a < NA => {
                self.acc[a].up = false;
                if self.amnesia {
                    (self.acc[a].promised, self.acc[a].accepted) = (0, None);
                }
            }
            Ev::Crash(a) => {
                let pr = &mut self.props[a - NA];
                pr.up = false;
                pr.phase = Phase::Idle;
                pr.learner = Learner::default(); // volatile: relearned when it next runs a round
            }
            Ev::Restart(a) if a < NA => self.acc[a].up = true,
            Ev::Restart(a) => {
                self.props[a - NA].up = true;
                self.s.at(self.s.now + 1, Ev::Start(a - NA));
            }
            Ev::Calm => {
                self.s.net = CALM;
                for a in 0..NA + NP {
                    self.s.at(self.s.now + 1, Ev::Restart(a));
                }
            }
        }
        self.check()?;
        Ok(true)
    }

    fn deliver(&mut self, from: usize, to: usize, m: Msg) {
        if to < NA {
            if !self.acc[to].up {
                return;
            }
            match m {
                Msg::Prepare(b) => {
                    let r = self.acc[to].on_prepare(b);
                    self.send(to, from, r);
                }
                Msg::Accept(b, v) => match self.acc[to].on_accept(b, v) {
                    Msg::Accepted { b, v } => {
                        self.accept_log.push((to, b, v));
                        // Broadcast to every learner and proposer: they all count acceptances themselves.
                        for t in NA..NA + NP + NL {
                            self.send(to, t, Msg::Accepted { b, v });
                        }
                    }
                    nack => self.send(to, from, nack),
                },
                _ => {}
            }
        } else if to < learner_addr(0) {
            self.proposer_msg(to - NA, from, m);
        } else if let Msg::Accepted { b, v } = m {
            self.learners[to - learner_addr(0)].on_accepted(from, b, v);
        }
    }

    fn proposer_msg(&mut self, p: usize, from: usize, m: Msg) {
        if !self.props[p].up {
            return;
        }
        let pr = &mut self.props[p];
        match m {
            Msg::Promise { b, acc } if b == pr.ballot && pr.phase == Phase::Preparing => {
                pr.promises.insert(from, acc);
                if pr.promises.len() >= MAJ {
                    // THE Paxos rule: adopt the value of the highest-ballot accepted proposal, else use our own.
                    let v = pr
                        .promises
                        .values()
                        .flatten()
                        .max_by_key(|(b, _)| *b)
                        .map_or(pr.own, |(_, v)| *v);
                    pr.phase = Phase::Proposing;
                    let b = pr.ballot;
                    for a in 0..NA {
                        self.send(prop_addr(p), a, Msg::Accept(b, v));
                    }
                }
            }
            Msg::Nack { b, promised } if b == pr.ballot && pr.learner.chosen.is_none() => {
                pr.round_hi = pr.round_hi.max(round_of(promised));
                pr.phase = Phase::Idle;
                if self.policy == Policy::Eager {
                    self.begin_round(p);
                } // no back-off: this is what duels
            }
            Msg::Accepted { b, v } => pr.learner.on_accepted(from, b, v),
            _ => {}
        }
    }

    /// Safety: at most one value is ever chosen, and a chosen value never changes. Also every learner agrees with it.
    fn check(&mut self) -> Result<(), String> {
        while self.chk.seen < self.accept_log.len() {
            let (a, b, v) = self.accept_log[self.chk.seen];
            self.chk.seen += 1;
            let m = self.chk.tally.entry(b).or_default();
            if m.values().any(|&x| x != v) {
                return Err(format!("ballot {b} carries two different values"));
            }
            m.insert(a, v);
            if m.len() >= MAJ {
                match self.chk.chosen {
                    Some(c) if c != v => {
                        return Err(format!(
                            "SAFETY: value {c} was chosen, then {v} was chosen at ballot {b}"
                        ));
                    }
                    Some(_) => {}
                    None => {
                        self.chk.chosen = Some(v);
                        self.decided_at = self.s.now;
                    }
                }
            }
        }
        let claims = self
            .props
            .iter()
            .filter_map(|p| p.learner.chosen)
            .chain(self.learners.iter().filter_map(|l| l.chosen));
        for c in claims {
            if self.chk.chosen != Some(c) {
                return Err(format!(
                    "a learner decided {c} but the chosen value is {:?}",
                    self.chk.chosen
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn run(&mut self, limit: u64) -> Result<(), String> {
        while self.step(limit)? {}
        self.s.now = self.s.now.max(limit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sched::CALM;

    #[test]
    fn a_lone_proposer_on_a_calm_network_chooses_its_own_value_in_one_ballot() {
        let mut sim = Single::new(1, CALM, Policy::Leader);
        sim.s.at(0, Ev::Start(2));
        sim.run(2000).expect("safety");
        assert_eq!(sim.chk.chosen, Some(102));
        assert_eq!(sim.ballots_started, 1);
        assert!(sim.learners.iter().all(|l| l.chosen == Some(102)));
    }
}
