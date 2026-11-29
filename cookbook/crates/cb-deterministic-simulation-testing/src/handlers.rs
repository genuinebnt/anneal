//! Every message a node receives: votes, AppendEntries (where the `AckBeforeFsync` bug lives) and its responses, and
//! client requests (where the `StaleLeaderRead` bug lives). A reply that depends on new state waits for its fsync.

use crate::sim::Sim;
use crate::state::{Entry, Msg, Res, Role};
use crate::{N, NONE, Variant};

impl Sim {
    pub(crate) fn handle(&mut self, to: usize, from: usize, msg: Msg) {
        if !self.nodes[to].up || (from != NONE && !self.linked(from, to)) {
            return;
        }
        match msg {
            Msg::ReqVote {
                term,
                cand,
                last_idx,
                last_term,
            } => {
                let mut changed = false;
                if term > self.nodes[to].term {
                    changed = self.become_follower(to, term);
                }
                let nd = &self.nodes[to];
                let up_to_date = last_term > nd.last_term()
                    || (last_term == nd.last_term() && last_idx >= nd.last_idx());
                let grant = term == nd.term && up_to_date && nd.voted.is_none_or(|v| v == cand);
                if grant && nd.voted != Some(cand) {
                    self.nodes[to].voted = Some(cand);
                    changed = true;
                    self.reset_election(to);
                }
                let ticket = if changed {
                    self.persist(to)
                } else {
                    self.nodes[to].last_ticket
                };
                let t = self.nodes[to].term;
                self.reply_after(
                    to,
                    ticket,
                    from,
                    Msg::VoteResp {
                        term: t,
                        granted: grant,
                    },
                );
            }
            Msg::VoteResp { term, granted } => {
                if term > self.nodes[to].term {
                    self.become_follower(to, term);
                    self.persist(to);
                } else if self.nodes[to].role == Role::Candidate
                    && term == self.nodes[to].term
                    && granted
                {
                    self.nodes[to].votes.insert(from);
                    if self.nodes[to].votes.len() >= 2 {
                        self.become_leader(to);
                    }
                }
            }
            Msg::Append {
                term,
                leader,
                prev_idx,
                prev_term,
                entries,
                commit,
            } => self.on_append(to, from, term, leader, prev_idx, prev_term, entries, commit),
            Msg::AppendResp {
                term,
                success,
                match_idx,
            } => {
                if term > self.nodes[to].term {
                    self.become_follower(to, term);
                    self.persist(to);
                    return;
                }
                if self.nodes[to].role != Role::Leader || term != self.nodes[to].term {
                    return;
                }
                if success {
                    let nd = &mut self.nodes[to];
                    nd.match_idx[from] = nd.match_idx[from].max(match_idx);
                    nd.next_idx[from] = nd.match_idx[from] + 1;
                    let more = nd.next_idx[from] <= nd.log.len();
                    self.leader_try_commit(to);
                    if more {
                        self.send_append(to, from);
                    }
                } else {
                    let nd = &mut self.nodes[to];
                    nd.next_idx[from] = (nd.next_idx[from].saturating_sub(1))
                        .max(nd.match_idx[from] + 1)
                        .max(1);
                    self.send_append(to, from);
                }
            }
            Msg::Client { op } => self.on_client(to, op),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_append(
        &mut self,
        n: usize,
        from: usize,
        term: u64,
        leader: usize,
        prev_idx: usize,
        prev_term: u64,
        entries: Vec<Entry>,
        commit: usize,
    ) {
        if term < self.nodes[n].term {
            let t = self.nodes[n].term;
            self.send(
                n,
                from,
                Msg::AppendResp {
                    term: t,
                    success: false,
                    match_idx: 0,
                },
            );
            return;
        }
        let mut changed = self.become_follower(n, term);
        self.nodes[n].leader_hint = leader;
        self.reset_election(n);
        let nd = &mut self.nodes[n];
        let consistent =
            prev_idx == 0 || (nd.log.len() >= prev_idx && nd.log[prev_idx - 1].term == prev_term);
        if !consistent {
            let ticket = if changed {
                self.persist(n)
            } else {
                self.nodes[n].last_ticket
            };
            let t = self.nodes[n].term;
            self.reply_after(
                n,
                ticket,
                from,
                Msg::AppendResp {
                    term: t,
                    success: false,
                    match_idx: 0,
                },
            );
            return;
        }
        for (i, e) in entries.iter().enumerate() {
            let idx = prev_idx + 1 + i;
            if idx <= nd.log.len() {
                if nd.log[idx - 1].term != e.term {
                    nd.log.truncate(idx - 1); // conflict: the leader's log wins
                    nd.log.push(e.clone());
                    changed = true;
                }
            } else {
                nd.log.push(e.clone());
                changed = true;
            }
        }
        let last_new = prev_idx + entries.len();
        let new_commit = commit.min(last_new);
        let ticket = if changed {
            self.persist(n)
        } else {
            self.nodes[n].last_ticket
        };
        let t = self.nodes[n].term;
        let resp = Msg::AppendResp {
            term: t,
            success: true,
            match_idx: last_new,
        };
        if self.variant == Variant::AckBeforeFsync && !entries.is_empty() {
            self.send(n, from, resp); // BUG: acknowledge before the entries are durable
            if self.buggify(150) {
                let down = 5 + self.rng.below(30);
                self.crash(n, down); // ...and die right after, losing them
                return;
            }
        } else {
            self.reply_after(n, ticket, from, resp);
        }
        if new_commit > self.nodes[n].commit {
            self.advance_commit(n, new_commit);
        }
    }
    fn on_client(&mut self, n: usize, op: usize) {
        if self.nodes[n].role != Role::Leader {
            let hint = self.nodes[n].leader_hint;
            self.client_reply(op, Res::NotLeader(hint));
            return;
        }
        let spec = self.specs[&op].clone();
        if self.variant == Variant::StaleLeaderRead && spec.put.is_none() {
            let v = self.nodes[n].kv.get(&spec.key).copied();
            self.client_reply(op, Res::Val(v)); // BUG: local read, leadership never confirmed
            return;
        }
        let nd = &mut self.nodes[n];
        let idx = match nd.log.iter().position(|e| e.op == Some(op)) {
            Some(i) => i + 1, // a retry of an op we already hold
            None => {
                let term = nd.term;
                nd.log.push(Entry { term, op: Some(op) });
                nd.log.len()
            }
        };
        if idx <= nd.commit {
            // a retry of an op that already committed (the first reply was lost): answer from current state
            let res = match spec.put {
                Some(_) => Res::Ok,
                None => Res::Val(nd.kv.get(&spec.key).copied()),
            };
            self.client_reply(op, res);
            return;
        }
        nd.pending.insert(idx, op);
        if idx > nd.commit && nd.commit < nd.log.len() {
            self.persist(n);
        }
        for p in (0..N).filter(|&p| p != n) {
            self.send_append(n, p);
        }
    }
}
