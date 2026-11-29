//! Part 2, Multi-Paxos. One leader runs phase 1 ONCE for every future slot, then each command costs one round trip
//! (phase 2). A new leader merges the promises, re-proposes every slot that may have been chosen and fills holes with
//! no-ops. The checker asserts per slot, after every event, that a chosen value never changes and every replica learns it.

use std::collections::{BTreeMap, BTreeSet};

use crate::sched::{CALM, Net, Sched};
use crate::{Ballot, NOOP, Val, ballot, round_of};

pub(crate) const NR: usize = 5;
const MAJR: usize = NR / 2 + 1;
const HB: u64 = 60;

#[derive(Clone, Debug)]
pub(crate) enum M2 {
    Prepare(Ballot),
    Promise {
        b: Ballot,
        accepted: BTreeMap<usize, (Ballot, Val)>,
    },
    Nack {
        promised: Ballot,
    },
    Accept {
        b: Ballot,
        slot: usize,
        v: Val,
    },
    Accepted {
        b: Ballot,
        slot: usize,
    },
    /// Leader heartbeat that also carries the decided prefix (a real system sends only the range a follower lacks).
    Hb {
        b: Ballot,
        decided: Vec<Val>,
    },
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Role {
    Follower,
    Candidate,
    Leader,
}

pub(crate) struct Replica {
    up: bool,
    // ---- persistent
    promised: Ballot,
    accepted: BTreeMap<usize, (Ballot, Val)>,
    // ---- volatile
    role: Role,
    ballot: Ballot,
    promises: BTreeMap<usize, BTreeMap<usize, (Ballot, Val)>>,
    next_slot: usize,
    proposed: BTreeMap<usize, Val>,
    acks: BTreeMap<usize, BTreeSet<usize>>,
    decided: BTreeMap<usize, Val>,
    pub(crate) epoch: u64,
}

pub(crate) enum Ev2 {
    Msg { from: usize, to: usize, m: M2 },
    Election { r: usize, epoch: u64 },
    Tick { r: usize, epoch: u64 },
    Submit(Val),
    Crash(usize),
    Restart(usize),
    Calm,
}

pub(crate) struct Multi {
    pub(crate) s: Sched<Ev2>,
    pub(crate) reps: Vec<Replica>,
    pub(crate) trace: bool,
    accept_log: Vec<(usize, usize, Ballot, Val)>,
    learn_log: Vec<(usize, Val)>,
    seen: (usize, usize),
    tally: BTreeMap<(usize, Ballot), BTreeMap<usize, Val>>,
    pub(crate) chosen: BTreeMap<usize, Val>,
    pub(crate) prepares: u64,
    pub(crate) accepts: u64,
    pub(crate) retransmit: bool,
    pub(crate) acked: Vec<Val>,
}

macro_rules! say {
    ($m:expr, $($a:tt)*) => { if $m.trace { println!("  [{:>5}ms] {}", $m.s.now, format!($($a)*)); } };
}

impl Multi {
    pub(crate) fn new(seed: u64, net: Net) -> Multi {
        let reps = (0..NR)
            .map(|_| Replica {
                up: true,
                promised: 0,
                accepted: BTreeMap::new(),
                role: Role::Follower,
                ballot: 0,
                promises: BTreeMap::new(),
                next_slot: 0,
                proposed: BTreeMap::new(),
                acks: BTreeMap::new(),
                decided: BTreeMap::new(),
                epoch: 0,
            })
            .collect();
        let mut m = Multi {
            s: Sched::new(seed, net),
            reps,
            trace: false,
            accept_log: vec![],
            learn_log: vec![],
            seen: (0, 0),
            tally: BTreeMap::new(),
            chosen: BTreeMap::new(),
            prepares: 0,
            accepts: 0,
            retransmit: true,
            acked: vec![],
        };
        for r in 0..NR {
            m.reset_timer(r, if r == 0 { 100 } else { 300 });
        }
        m
    }

    fn reset_timer(&mut self, r: usize, base: u64) {
        self.reps[r].epoch += 1;
        let (epoch, d) = (self.reps[r].epoch, base + self.s.rng.below(200));
        self.s.at(self.s.now + d, Ev2::Election { r, epoch });
    }

    fn send(&mut self, from: usize, to: usize, m: M2) {
        self.s.transmit(from, to, || Ev2::Msg {
            from,
            to,
            m: m.clone(),
        });
    }

    fn broadcast(&mut self, from: usize, m: M2) {
        for to in (0..NR).filter(|&t| t != from) {
            self.send(from, to, m.clone());
        }
    }

    fn learn(&mut self, r: usize, slot: usize, v: Val) {
        if self.reps[r].decided.insert(slot, v).is_none() {
            self.learn_log.push((slot, v));
        }
    }

    pub(crate) fn leader(&self) -> Option<usize> {
        (0..NR)
            .filter(|&r| self.reps[r].up && self.reps[r].role == Role::Leader)
            .max_by_key(|&r| self.reps[r].ballot)
    }

    fn step_down(&mut self, r: usize) {
        if self.reps[r].role != Role::Follower {
            say!(self, "replica {r} sees a higher ballot: steps down");
            self.reps[r].role = Role::Follower;
        }
        self.reset_timer(r, 300);
    }

    fn accept_local(&mut self, r: usize, b: Ballot, slot: usize, v: Val) {
        self.reps[r].accepted.insert(slot, (b, v));
        self.accept_log.push((r, slot, b, v));
    }

    pub(crate) fn start_election(&mut self, r: usize) {
        let rep = &mut self.reps[r];
        rep.ballot = ballot(round_of(rep.promised) + 1, r);
        rep.promised = rep.ballot;
        rep.role = Role::Candidate;
        rep.promises = BTreeMap::from([(r, rep.accepted.clone())]);
        let b = rep.ballot;
        say!(
            self,
            "replica {r} runs PHASE 1 once for ALL slots with ballot {b}"
        );
        self.prepares += (NR - 1) as u64;
        self.broadcast(r, M2::Prepare(b));
        self.reset_timer(r, 300);
    }

    /// Phase 1 done: re-propose every slot that may have been chosen (highest-ballot value) and plug holes with no-ops.
    fn become_leader(&mut self, r: usize) {
        let mut merged: BTreeMap<usize, (Ballot, Val)> = BTreeMap::new();
        for acc in self.reps[r].promises.values() {
            for (&slot, &(b, v)) in acc {
                if merged.get(&slot).is_none_or(|&(mb, _)| b > mb) {
                    merged.insert(slot, (b, v));
                }
            }
        }
        let top = merged.keys().next_back().map_or(0, |&s| s + 1);
        let rep = &mut self.reps[r];
        rep.role = Role::Leader;
        rep.epoch += 1;
        rep.next_slot = top.max(rep.decided.keys().next_back().map_or(0, |&s| s + 1));
        rep.proposed.clear();
        rep.acks.clear();
        let (b, epoch) = (rep.ballot, rep.epoch);
        let holes = (0..top).filter(|s| !merged.contains_key(s)).count();
        say!(
            self,
            "replica {r} is LEADER (ballot {b}): recovered {} slots from promises, filling {holes} hole(s) with no-ops, next slot {}",
            merged.len(),
            self.reps[r].next_slot
        );
        for slot in 0..top {
            let v = merged.get(&slot).map_or(NOOP, |&(_, v)| v);
            self.phase2(r, slot, v);
        }
        self.s.at(self.s.now + 1, Ev2::Tick { r, epoch });
    }

    /// Phase 2 only: ONE round trip per command once a leader is established.
    fn phase2(&mut self, r: usize, slot: usize, v: Val) {
        let b = self.reps[r].ballot;
        self.reps[r].proposed.insert(slot, v);
        self.accept_local(r, b, slot, v);
        self.reps[r].acks.entry(slot).or_default().insert(r);
        self.accepts += (NR - 1) as u64;
        self.broadcast(r, M2::Accept { b, slot, v });
    }

    pub(crate) fn prefix(&self, r: usize) -> Vec<Val> {
        let d = &self.reps[r].decided;
        (0..).map_while(|s| d.get(&s).copied()).collect()
    }

    fn step(&mut self, limit: u64) -> Result<bool, String> {
        let Some(ev) = self.s.pop_until(limit) else {
            return Ok(false);
        };
        match ev {
            Ev2::Msg { from, to, m } if self.reps[to].up => self.deliver(from, to, m),
            Ev2::Msg { .. } => {}
            Ev2::Election { r, epoch } => {
                if self.reps[r].up
                    && self.reps[r].epoch == epoch
                    && self.reps[r].role != Role::Leader
                {
                    self.start_election(r);
                }
            }
            Ev2::Tick { r, epoch } => {
                if self.reps[r].up
                    && self.reps[r].epoch == epoch
                    && self.reps[r].role == Role::Leader
                {
                    let (b, decided) = (self.reps[r].ballot, self.prefix(r));
                    self.broadcast(r, M2::Hb { b, decided });
                    // Lost Accepts are simply re-sent until a majority acknowledges (acceptors treat repeats idempotently).
                    let pending: Vec<(usize, Val)> = self.reps[r]
                        .proposed
                        .iter()
                        .filter(|(s, _)| !self.reps[r].decided.contains_key(s))
                        .map(|(&s, &v)| (s, v))
                        .collect();
                    let resend = self.retransmit;
                    for (slot, v) in pending.into_iter().filter(|_| resend) {
                        self.broadcast(r, M2::Accept { b, slot, v });
                    }
                    self.s.at(self.s.now + HB, Ev2::Tick { r, epoch });
                }
            }
            Ev2::Submit(cmd) => {
                if let Some(l) = self.leader() {
                    let slot = self.reps[l].next_slot;
                    self.reps[l].next_slot += 1;
                    say!(
                        self,
                        "leader {l} assigns command {cmd} to slot {slot} (no phase 1)"
                    );
                    self.phase2(l, slot, cmd);
                }
            }
            Ev2::Crash(r) => {
                say!(
                    self,
                    "replica {r} CRASHES (keeps promised and accepted on disk)"
                );
                let rep = &mut self.reps[r];
                (rep.up, rep.role, rep.decided) = (false, Role::Follower, BTreeMap::new());
            }
            Ev2::Restart(r) if !self.reps[r].up => {
                say!(self, "replica {r} RESTARTS");
                self.reps[r].up = true;
                self.reset_timer(r, 300);
            }
            Ev2::Restart(_) => {}
            Ev2::Calm => {
                self.s.net = CALM;
                self.s.blocked.clear();
                for r in 0..NR {
                    self.s.at(self.s.now + 1, Ev2::Restart(r));
                }
            }
        }
        self.check()?;
        Ok(true)
    }

    fn deliver(&mut self, from: usize, to: usize, m: M2) {
        match m {
            M2::Prepare(b) if b > self.reps[to].promised => {
                self.reps[to].promised = b;
                if self.reps[to].role != Role::Follower {
                    self.step_down(to);
                }
                let accepted = self.reps[to].accepted.clone();
                self.send(to, from, M2::Promise { b, accepted });
            }
            M2::Prepare(_) | M2::Accept { .. } if !self.accept_ok(to, &m) => {
                let promised = self.reps[to].promised;
                self.send(to, from, M2::Nack { promised });
            }
            M2::Accept { b, slot, v } => {
                self.reps[to].promised = b;
                if self.reps[to].role != Role::Follower && b > self.reps[to].ballot {
                    self.step_down(to);
                }
                self.accept_local(to, b, slot, v);
                self.send(to, from, M2::Accepted { b, slot });
            }
            M2::Promise { b, accepted }
                if self.reps[to].role == Role::Candidate && b == self.reps[to].ballot =>
            {
                self.reps[to].promises.insert(from, accepted);
                if self.reps[to].promises.len() >= MAJR {
                    self.become_leader(to);
                }
            }
            M2::Accepted { b, slot }
                if self.reps[to].role == Role::Leader && b == self.reps[to].ballot =>
            {
                let rep = &mut self.reps[to];
                let acks = rep.acks.entry(slot).or_default();
                acks.insert(from);
                if acks.len() >= MAJR && !rep.decided.contains_key(&slot) {
                    let v = rep.proposed[&slot];
                    self.learn(to, slot, v);
                    if v != NOOP {
                        self.acked.push(v);
                    }
                    say!(self, "slot {slot} = {v} chosen by a majority at the leader");
                }
            }
            M2::Nack { promised }
                if promised > self.reps[to].ballot && self.reps[to].role != Role::Follower =>
            {
                self.step_down(to);
            }
            M2::Hb { b, decided } if b >= self.reps[to].promised => {
                if self.reps[to].role != Role::Follower && b > self.reps[to].ballot {
                    self.step_down(to);
                } else if self.reps[to].role == Role::Follower {
                    self.reset_timer(to, 300);
                }
                for (slot, v) in decided.into_iter().enumerate() {
                    self.learn(to, slot, v);
                }
            }
            _ => {}
        }
    }

    /// An Accept is acceptable iff its ballot is not below the promise.
    fn accept_ok(&self, to: usize, m: &M2) -> bool {
        matches!(m, M2::Accept { b, .. } if *b >= self.reps[to].promised)
    }

    /// Safety per slot: a value is chosen when a majority accepted the same (slot, ballot); it never changes, and every
    /// replica's decided entry equals it. Run after every event.
    fn check(&mut self) -> Result<(), String> {
        while self.seen.0 < self.accept_log.len() {
            let (r, slot, b, v) = self.accept_log[self.seen.0];
            self.seen.0 += 1;
            let m = self.tally.entry((slot, b)).or_default();
            if m.values().any(|&x| x != v) {
                return Err(format!("slot {slot} ballot {b} carries two values"));
            }
            m.insert(r, v);
            if m.len() >= MAJR {
                if let Some(&c) = self.chosen.get(&slot)
                    && c != v
                {
                    return Err(format!(
                        "SAFETY: slot {slot} chosen as {c}, later chosen as {v}"
                    ));
                }
                self.chosen.insert(slot, v);
            }
        }
        while self.seen.1 < self.learn_log.len() {
            let (slot, v) = self.learn_log[self.seen.1];
            self.seen.1 += 1;
            if self.chosen.get(&slot) != Some(&v) {
                return Err(format!(
                    "a replica learned slot {slot} = {v}, but chosen is {:?}",
                    self.chosen.get(&slot)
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
    pub(crate) fn run_for(&mut self, d: u64) -> Result<(), String> {
        self.run(self.s.now + d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sched::CALM;

    #[test]
    fn a_new_leader_reproposes_the_highest_ballot_value_and_fills_holes_with_no_ops() {
        let mut m = Multi::new(1, CALM);
        let (low, high) = (ballot(1, 1), ballot(2, 2));
        m.reps[0].ballot = ballot(3, 0);
        m.reps[0].promises = BTreeMap::from([
            (1, BTreeMap::from([(0, (low, 11)), (2, (low, 33))])),
            (2, BTreeMap::from([(0, (high, 12))])),
        ]);
        m.become_leader(0);
        let proposed: Vec<(usize, Val)> =
            m.reps[0].proposed.iter().map(|(&s, &v)| (s, v)).collect();
        assert_eq!(proposed, vec![(0, 12), (1, NOOP), (2, 33)]);
        assert_eq!(m.reps[0].next_slot, 3);
    }

    #[test]
    fn an_accept_below_the_promise_is_refused() {
        let mut m = Multi::new(1, CALM);
        m.reps[1].promised = ballot(4, 0);
        assert!(!m.accept_ok(
            1,
            &M2::Accept {
                b: ballot(3, 2),
                slot: 0,
                v: 5
            }
        ));
        assert!(m.accept_ok(
            1,
            &M2::Accept {
                b: ballot(4, 0),
                slot: 0,
                v: 5
            }
        ));
    }
}
