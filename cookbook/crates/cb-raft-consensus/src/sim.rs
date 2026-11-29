//! The simulator: a queue of events ordered by (time, sequence number), a network that drops, duplicates and delays,
//! election timers that are cancelled by bumping an epoch, and the faults (crash, restart, partitions). `step` handles
//! one event and then runs the full invariant checker.

use std::collections::BTreeMap;

use crate::checker::Checker;
use crate::protocol::{Msg, Node, Role};
use crate::world::{Ev, Net, Rng, Stats, say};
use crate::{ELECT_MIN, ELECT_SPAN, HEARTBEAT, N};

pub(crate) struct Sim {
    pub(crate) now: u64,
    seq: u64,
    q: BTreeMap<(u64, u64), Ev>,
    pub(crate) nodes: Vec<Node>,
    rng: Rng,
    net: Net,
    pub(crate) group: [u8; N],
    pub(crate) trace: bool,
    pub(crate) chk: Checker,
    pub(crate) stats: Stats,
    /// Deliberately broken voting rule, used only to show the checker has teeth.
    pub(crate) bug_ignore_log_check: bool,
}

impl Sim {
    pub(crate) fn new(seed: u64, net: Net) -> Sim {
        let mut s = Sim {
            now: 0,
            seq: 0,
            q: BTreeMap::new(),
            nodes: (0..N).map(|_| Node::new()).collect(),
            rng: Rng::new(seed),
            net,
            group: [0; N],
            trace: false,
            chk: Checker::new(),
            stats: Stats::default(),
            bug_ignore_log_check: false,
        };
        for i in 0..N {
            s.reset_timer(i);
        }
        s
    }

    pub(crate) fn schedule(&mut self, at: u64, ev: Ev) {
        self.seq += 1;
        self.q.insert((at, self.seq), ev);
    }

    pub(crate) fn send(&mut self, from: usize, to: usize, msg: Msg) {
        self.stats.sent += 1;
        if self.rng.chance(self.net.drop_pct) {
            self.stats.dropped += 1;
            return;
        }
        let copies = if self.rng.chance(self.net.dup_pct) {
            2
        } else {
            1
        };
        self.stats.duplicated += copies - 1;
        for _ in 0..copies {
            let mut d = self.rng.range(self.net.min_delay, self.net.max_delay);
            if self.rng.chance(self.net.spike_pct) {
                d += self.rng.range(100, 300); // a straggler: overtaken by later messages
            }
            self.schedule(
                self.now + d,
                Ev::Deliver {
                    from,
                    to,
                    msg: msg.clone(),
                },
            );
        }
    }

    /// Randomised timeouts are what makes split votes rare and self-correcting.
    pub(crate) fn reset_timer(&mut self, i: usize) {
        self.nodes[i].epoch += 1;
        let epoch = self.nodes[i].epoch;
        let at = self.now + ELECT_MIN + self.rng.below(ELECT_SPAN);
        self.schedule(at, Ev::Election { node: i, epoch });
    }

    /// Process one event and run the full invariant checker. `Ok(false)` means the queue is empty.
    fn step(&mut self) -> Result<bool, String> {
        let Some(((t, _), ev)) = self.q.pop_first() else {
            return Ok(false);
        };
        self.now = t;
        self.stats.events += 1;
        self.dispatch(ev);
        self.stats.max_term = self
            .stats
            .max_term
            .max(self.nodes.iter().map(|n| n.p.term).max().unwrap());
        self.chk.check(&self.nodes)?;
        Ok(true)
    }

    pub(crate) fn run_until(&mut self, t: u64) -> Result<(), String> {
        while self.q.first_key_value().is_some_and(|(k, _)| k.0 <= t) {
            self.step()?;
        }
        self.now = self.now.max(t);
        Ok(())
    }

    fn dispatch(&mut self, ev: Ev) {
        match ev {
            Ev::Deliver { from, to, msg } => {
                if self.nodes[to].up && self.group[from] == self.group[to] {
                    self.handle(to, from, msg);
                }
            }
            Ev::Election { node, epoch } => {
                let n = &self.nodes[node];
                if n.up && n.epoch == epoch && n.role != Role::Leader {
                    self.start_election(node);
                }
            }
            Ev::Heartbeat { node, epoch } => {
                let n = &self.nodes[node];
                if n.up && n.epoch == epoch && n.role == Role::Leader {
                    self.broadcast_append(node);
                    self.schedule(self.now + HEARTBEAT, Ev::Heartbeat { node, epoch });
                }
            }
            Ev::Crash(i) => self.crash(i),
            Ev::Restart(i) => self.restart(i),
            Ev::Partition(g) => self.group = g,
            Ev::Propose(cmd) => {
                self.propose(cmd);
            }
            Ev::Stabilize { down } => {
                self.group = [0; N];
                self.net = Net::calm();
                for i in 0..N {
                    if down.contains(&i) {
                        self.crash(i);
                    } else {
                        self.restart(i);
                    }
                }
            }
        }
    }

    pub(crate) fn crash(&mut self, i: usize) {
        if !self.nodes[i].up {
            return;
        }
        say!(
            self,
            "node {i} CRASHES (role {:?}, term {}, log len {})",
            self.nodes[i].role,
            self.nodes[i].p.term,
            self.nodes[i].last_index()
        );
        self.stats.crashes += 1;
        let n = &mut self.nodes[i];
        n.up = false;
        n.role = Role::Follower;
    }

    /// Restart keeps only `Persist`: commit index, applied state and leader bookkeeping are rebuilt from the leader.
    pub(crate) fn restart(&mut self, i: usize) {
        if self.nodes[i].up {
            return;
        }
        let n = &mut self.nodes[i];
        n.up = true;
        n.incarnation += 1;
        n.role = Role::Follower;
        n.votes.clear();
        n.commit = 0;
        n.applied.clear();
        n.kv.clear();
        say!(
            self,
            "node {i} RESTARTS from disk: term {}, votedFor {:?}, log len {}, commit forgotten",
            n.p.term,
            n.p.voted_for,
            n.last_index()
        );
        self.reset_timer(i);
    }

    pub(crate) fn isolate(&mut self, i: usize) {
        self.group = [0; N];
        self.group[i] = 1;
    }

    /// The live leader with the highest term, if any.
    pub(crate) fn leader(&self) -> Option<usize> {
        (0..N)
            .filter(|&i| self.nodes[i].up && self.nodes[i].role == Role::Leader)
            .max_by_key(|&i| self.nodes[i].p.term)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Cmd, Entry};

    #[test]
    fn a_restart_keeps_only_the_persistent_state() {
        let mut s = Sim::new(3, Net::calm());
        let n = &mut s.nodes[2];
        n.p.term = 5;
        n.p.voted_for = Some(1);
        n.p.log.push(Entry {
            term: 5,
            cmd: Cmd::Put(1, 2),
        });
        n.commit = 1;
        n.apply();
        s.crash(2);
        assert!(!s.nodes[2].up);
        s.restart(2);
        let n = &s.nodes[2];
        assert!(n.up && n.incarnation == 1 && n.role == Role::Follower);
        assert_eq!((n.p.term, n.p.voted_for, n.last_index()), (5, Some(1), 1));
        assert_eq!(
            (n.commit, n.applied.len(), n.kv.len()),
            (0, 0, 0),
            "volatile state is forgotten"
        );
    }

    #[test]
    fn a_calm_cluster_elects_exactly_one_leader() {
        let mut s = Sim::new(11, Net::calm());
        s.run_until(800).unwrap();
        let l = s.leader().expect("a leader within 800ms");
        let leaders = s.nodes.iter().filter(|n| n.role == Role::Leader).count();
        assert_eq!(leaders, 1);
        assert!(s.nodes.iter().all(|n| n.p.term == s.nodes[l].p.term));
    }
}
