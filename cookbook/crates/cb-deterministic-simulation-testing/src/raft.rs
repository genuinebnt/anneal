//! Raft's own steps: becoming a follower, the election timer and ticks, elections, becoming leader (with the election
//! safety and leader completeness checks), AppendEntries from the leader, the commit rule and applying entries.

use std::collections::BTreeSet;

use crate::sim::Sim;
use crate::state::{Entry, Ev, Msg, Res, Role};
use crate::{N, NONE};

impl Sim {
    pub(crate) fn become_follower(&mut self, n: usize, term: u64) -> bool {
        let nd = &mut self.nodes[n];
        let changed = term > nd.term;
        if changed {
            nd.term = term;
            nd.voted = None;
        }
        if nd.role != Role::Follower {
            nd.pending.clear();
            nd.leader_hint = NONE; // a deposed leader must not keep pointing clients at itself
        }
        nd.role = Role::Follower;
        changed
    }
    pub(crate) fn reset_election(&mut self, n: usize) {
        let d = if self.buggify(50) {
            12
        } else {
            40 + self.rng.below(40)
        };
        self.nodes[n].election_deadline = self.now + d;
    }
    pub(crate) fn tick(&mut self, n: usize) {
        let epoch = self.nodes[n].epoch;
        self.after(2, Ev::Tick { node: n, epoch });
        match self.nodes[n].role {
            Role::Leader => {
                if self.now >= self.nodes[n].next_hb {
                    self.nodes[n].next_hb = self.now + 6;
                    for p in (0..N).filter(|&p| p != n) {
                        self.send_append(n, p);
                    }
                }
            }
            _ => {
                if self.now >= self.nodes[n].election_deadline {
                    self.start_election(n);
                }
            }
        }
    }
    fn start_election(&mut self, n: usize) {
        let nd = &mut self.nodes[n];
        nd.term += 1;
        nd.voted = Some(n);
        nd.role = Role::Candidate;
        nd.votes = BTreeSet::from([n]);
        let (term, li, lt) = (nd.term, nd.last_idx(), nd.last_term());
        self.reset_election(n);
        self.tr("election", n as u64, term, 0);
        let ticket = self.persist(n);
        for p in (0..N).filter(|&p| p != n) {
            self.reply_after(
                n,
                ticket,
                p,
                Msg::ReqVote {
                    term,
                    cand: n,
                    last_idx: li,
                    last_term: lt,
                },
            );
        }
    }
    pub(crate) fn become_leader(&mut self, n: usize) {
        let term = self.nodes[n].term;
        if let Some(&other) = self.leaders.get(&term)
            && other != n
        {
            self.violate(format!(
                "ELECTION SAFETY: two leaders in term {term}: {other} and {n}"
            ));
        }
        self.leaders.insert(term, n);
        // LEADER COMPLETENESS: every entry ever committed must be in this log
        let missing: Vec<usize> = self
            .committed
            .iter()
            .filter(|(i, e)| self.nodes[n].log.get(**i - 1) != Some(*e))
            .map(|(i, _)| *i)
            .collect();
        if let Some(i) = missing.first() {
            self.violate(format!("LEADER COMPLETENESS: node {n} became leader in term {term} without committed entry #{i}"));
        }
        let nd = &mut self.nodes[n];
        nd.role = Role::Leader;
        nd.leader_hint = n;
        nd.next_idx = [nd.log.len() + 1; N];
        nd.match_idx = [0; N];
        nd.next_hb = 0;
        nd.log.push(Entry { term, op: None }); // no-op so entries of older terms can commit
        self.tr("leader", n as u64, term, 0);
        self.persist(n);
        for p in (0..N).filter(|&p| p != n) {
            self.send_append(n, p);
        }
    }
    pub(crate) fn send_append(&mut self, n: usize, p: usize) {
        let nd = &self.nodes[n];
        let next = nd.next_idx[p].clamp(1, nd.log.len() + 1);
        let prev_idx = next - 1;
        let prev_term = if prev_idx == 0 {
            0
        } else {
            nd.log[prev_idx - 1].term
        };
        let entries: Vec<Entry> = nd.log[prev_idx..].iter().take(6).cloned().collect();
        let msg = Msg::Append {
            term: nd.term,
            leader: n,
            prev_idx,
            prev_term,
            entries,
            commit: nd.commit,
        };
        self.send(n, p, msg);
    }
    pub(crate) fn leader_try_commit(&mut self, n: usize) {
        let nd = &self.nodes[n];
        let own = nd.disk.log.len().min(nd.log.len()); // only the DURABLE part of our own log counts toward the quorum
        let mut target = None;
        for idx in (nd.commit + 1..=nd.log.len()).rev() {
            if nd.log[idx - 1].term != nd.term {
                break;
            }
            let count = (own >= idx) as usize
                + (0..N).filter(|&p| p != n && nd.match_idx[p] >= idx).count();
            if count >= 2 {
                target = Some(idx);
                break;
            }
        }
        if let Some(idx) = target {
            self.advance_commit(n, idx);
            for p in (0..N).filter(|&p| p != n) {
                self.send_append(n, p); // tell followers promptly
            }
        }
    }
    pub(crate) fn advance_commit(&mut self, n: usize, new: usize) {
        for idx in self.nodes[n].commit + 1..=new {
            let e = self.nodes[n].log[idx - 1].clone();
            match self.committed.get(&idx) {
                Some(prev) if *prev != e => {
                    self.violate(format!(
                        "STATE MACHINE SAFETY: index {idx} committed as {prev:?} and as {e:?}"
                    ));
                }
                None => {
                    self.committed.insert(idx, e.clone());
                }
                _ => {}
            }
            self.apply(n, idx, &e);
        }
        self.nodes[n].commit = new;
        self.tr("commit", n as u64, new as u64, 0);
    }
    fn apply(&mut self, n: usize, idx: usize, e: &Entry) {
        self.nodes[n].applied = idx;
        let Some(op) = e.op else { return };
        let spec = self.specs[&op].clone();
        let res = match spec.put {
            Some(v) => {
                if self.nodes[n].applied_ops.insert(op) {
                    self.nodes[n].kv.insert(spec.key, v); // dedupe: a retried op is applied once
                }
                Res::Ok
            }
            None => Res::Val(self.nodes[n].kv.get(&spec.key).copied()),
        };
        if self.nodes[n].pending.remove(&idx) == Some(op) {
            self.client_reply(op, res);
        }
    }
    pub(crate) fn client_reply(&mut self, op: usize, res: Res) {
        if self.reliable || !self.rng.pm(50) {
            let d = 1 + self.rng.below(3);
            self.after(d, Ev::ClientReply { op, res });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Variant;

    #[test]
    fn a_second_leader_in_one_term_is_a_violation() {
        let mut s = Sim::new(1, Variant::Correct, &vec![], false);
        for n in [0, 1] {
            s.nodes[n].term = 2;
            s.become_leader(n);
        }
        let v = s.violation.expect("two leaders in term 2");
        assert!(v.contains("ELECTION SAFETY"), "{v}");
    }

    #[test]
    fn a_new_leader_appends_a_no_op_in_its_own_term() {
        let mut s = Sim::new(1, Variant::Correct, &vec![], false);
        s.nodes[0].term = 3;
        s.become_leader(0);
        assert_eq!(s.nodes[0].log, vec![Entry { term: 3, op: None }]);
        assert_eq!(s.nodes[0].role, Role::Leader);
    }
}
