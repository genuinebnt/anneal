//! The Raft rules, as methods on the simulator: stepping down on a higher term, elections, becoming leader (with the
//! no-op), proposing, AppendEntries on the leader's and the follower's side, and the commit rule (Figure 8).

use std::collections::BTreeSet;

use crate::protocol::{Cmd, Entry, Msg, Role};
use crate::sim::Sim;
use crate::world::{Ev, say};
use crate::{BATCH, HEARTBEAT, MAJ, N};

impl Sim {
    /// Seeing a higher term (in any message) demotes any role: that is how a stale leader learns it was deposed.
    fn step_down(&mut self, i: usize, term: u64) {
        let was = self.nodes[i].role;
        let n = &mut self.nodes[i];
        n.p.term = term;
        n.p.voted_for = None;
        n.role = Role::Follower;
        if was != Role::Follower {
            say!(
                self,
                "node {i} was {was:?}, sees term {term}: steps down to follower"
            );
            self.reset_timer(i);
        }
    }

    pub(crate) fn start_election(&mut self, i: usize) {
        let n = &mut self.nodes[i];
        n.p.term += 1;
        n.p.voted_for = Some(i);
        n.role = Role::Candidate;
        n.votes = BTreeSet::from([i]);
        let (term, last_idx, last_term) = (n.p.term, n.last_index(), n.last_term());
        say!(
            self,
            "node {i} election timeout: becomes CANDIDATE for term {term} (last log {last_idx}@{last_term})"
        );
        self.reset_timer(i);
        for p in (0..N).filter(|&p| p != i) {
            self.send(
                i,
                p,
                Msg::RequestVote {
                    term,
                    cand: i,
                    last_idx,
                    last_term,
                },
            );
        }
    }

    fn become_leader(&mut self, i: usize) {
        let n = &mut self.nodes[i];
        n.role = Role::Leader;
        n.epoch += 1; // cancels the election timer
        let len = n.last_index();
        n.next_index = [len + 1; N];
        n.match_index = [0; N];
        // The no-op lets the leader commit entries of earlier terms indirectly (Figure 8).
        n.p.log.push(Entry {
            term: n.p.term,
            cmd: Cmd::Noop,
        });
        n.match_index[i] = len + 1;
        let (epoch, term) = (n.epoch, n.p.term);
        self.stats.leaders_elected += 1;
        say!(
            self,
            "node {i} wins a majority: LEADER of term {term}, appends a no-op at index {}",
            len + 1
        );
        self.broadcast_append(i);
        self.schedule(self.now + HEARTBEAT, Ev::Heartbeat { node: i, epoch });
    }

    pub(crate) fn propose(&mut self, cmd: Cmd) -> Option<usize> {
        let l = self.leader()?;
        let n = &mut self.nodes[l];
        n.p.log.push(Entry {
            term: n.p.term,
            cmd: cmd.clone(),
        });
        n.match_index[l] = n.last_index();
        say!(
            self,
            "leader {l} appends {cmd:?} at index {} (term {})",
            n.last_index(),
            n.p.term
        );
        self.broadcast_append(l);
        Some(l)
    }

    pub(crate) fn broadcast_append(&mut self, l: usize) {
        for p in (0..N).filter(|&p| p != l) {
            self.send_append(l, p);
        }
    }

    fn send_append(&mut self, l: usize, p: usize) {
        let n = &self.nodes[l];
        let prev = n.next_index[p] - 1;
        let lo = prev.min(n.last_index());
        let hi = (lo + BATCH).min(n.last_index());
        let msg = Msg::Append {
            term: n.p.term,
            prev_idx: lo,
            prev_term: n.term_at(lo),
            entries: n.p.log[lo..hi].to_vec(),
            commit: n.commit,
        };
        self.send(l, p, msg);
    }

    /// Only entries of the leader's own term are committed by counting replicas.
    fn advance_commit(&mut self, l: usize) {
        let n = &mut self.nodes[l];
        let from = n.commit;
        for idx in (n.commit + 1..=n.last_index()).rev() {
            let replicas = (0..N).filter(|&p| n.match_index[p] >= idx).count();
            if replicas >= MAJ && n.term_at(idx) == n.p.term {
                n.commit = idx;
                break;
            }
        }
        if n.commit > from {
            n.apply();
            say!(
                self,
                "leader {l} commit {from} -> {} (majority replicated, term {})",
                self.nodes[l].commit,
                self.nodes[l].p.term
            );
        }
    }

    pub(crate) fn handle(&mut self, to: usize, from: usize, msg: Msg) {
        if msg.term() > self.nodes[to].p.term {
            self.step_down(to, msg.term());
        }
        match msg {
            Msg::RequestVote {
                term,
                cand,
                last_idx,
                last_term,
            } => self.on_request_vote(to, from, term, cand, last_idx, last_term),
            Msg::VoteResp { term, granted } => {
                let n = &mut self.nodes[to];
                if n.role == Role::Candidate && term == n.p.term && granted {
                    n.votes.insert(from);
                    if n.votes.len() >= MAJ {
                        self.become_leader(to);
                    }
                }
            }
            Msg::Append {
                term,
                prev_idx,
                prev_term,
                entries,
                commit,
            } => self.on_append(to, from, term, prev_idx, prev_term, entries, commit),
            Msg::AppendResp {
                term,
                ok,
                match_idx,
                hint,
            } => self.on_append_resp(to, from, term, ok, match_idx, hint),
        }
    }

    fn on_request_vote(
        &mut self,
        to: usize,
        from: usize,
        term: u64,
        cand: usize,
        last_idx: usize,
        last_term: u64,
    ) {
        let n = &mut self.nodes[to];
        let up_to_date = (last_term, last_idx) >= (n.last_term(), n.last_index());
        let log_ok = up_to_date || self.bug_ignore_log_check;
        let grant = term == n.p.term && log_ok && n.p.voted_for.is_none_or(|v| v == cand);
        if grant {
            n.p.voted_for = Some(cand); // persisted before the reply leaves the node
        }
        let reply = Msg::VoteResp {
            term: n.p.term,
            granted: grant,
        };
        if grant {
            say!(self, "node {to} votes for {cand} in term {term}");
            self.reset_timer(to);
        } else if term == self.nodes[to].p.term {
            say!(
                self,
                "node {to} refuses {cand} in term {term} (already voted {:?} or candidate log behind)",
                self.nodes[to].p.voted_for
            );
        }
        self.send(to, from, reply);
    }

    #[allow(clippy::too_many_arguments)]
    fn on_append(
        &mut self,
        to: usize,
        from: usize,
        term: u64,
        prev_idx: usize,
        prev_term: u64,
        entries: Vec<Entry>,
        commit: usize,
    ) {
        if term < self.nodes[to].p.term {
            let reply = Msg::AppendResp {
                term: self.nodes[to].p.term,
                ok: false,
                match_idx: 0,
                hint: 0,
            };
            self.send(to, from, reply);
            return;
        }
        // A valid leader for this term exists: a candidate of the same term concedes.
        if self.nodes[to].role == Role::Candidate {
            say!(
                self,
                "node {to} (candidate, term {term}) hears the term's leader {from}: becomes follower"
            );
            self.nodes[to].role = Role::Follower;
        }
        self.reset_timer(to);
        let n = &mut self.nodes[to];
        let ok = prev_idx <= n.last_index() && n.term_at(prev_idx) == prev_term;
        if !ok {
            let hint = n.last_index();
            say!(
                self,
                "node {to} REFUSES append from {from}: no entry {prev_idx}@{prev_term} (its log len {hint}); leader will back up"
            );
            let reply = Msg::AppendResp {
                term: n.p.term,
                ok: false,
                match_idx: 0,
                hint,
            };
            self.send(to, from, reply);
            return;
        }
        let mut truncated = 0;
        for (k, e) in entries.iter().enumerate() {
            let idx = prev_idx + 1 + k;
            if idx <= n.last_index() {
                if n.p.log[idx - 1].term == e.term {
                    continue; // already have it: never truncate on a match (duplicates and reordering)
                }
                truncated += n.last_index() - idx + 1;
                n.p.log.truncate(idx - 1);
            }
            n.p.log.push(e.clone());
        }
        let matched = prev_idx + entries.len();
        if commit > n.commit {
            n.commit = n.commit.max(commit.min(matched));
            n.apply();
        }
        let reply = Msg::AppendResp {
            term: n.p.term,
            ok: true,
            match_idx: matched,
            hint: 0,
        };
        if truncated > 0 {
            say!(
                self,
                "node {to} LOG REPAIR: discards {truncated} conflicting entries from the new leader {from}, log now len {}",
                self.nodes[to].last_index()
            );
        }
        self.send(to, from, reply);
    }

    fn on_append_resp(
        &mut self,
        l: usize,
        from: usize,
        term: u64,
        ok: bool,
        match_idx: usize,
        hint: usize,
    ) {
        let n = &mut self.nodes[l];
        if n.role != Role::Leader || term != n.p.term {
            return;
        }
        if ok {
            n.match_index[from] = n.match_index[from].max(match_idx);
            n.next_index[from] = n.next_index[from].max(n.match_index[from] + 1);
            let more = n.next_index[from] <= n.last_index();
            self.advance_commit(l);
            if more {
                self.send_append(l, from);
            }
        } else {
            // Back up, using the follower's length as a hint, but never below what is known to match.
            let floor = n.match_index[from] + 1;
            n.next_index[from] = (n.next_index[from] - 1).min(hint + 1).max(floor).max(1);
            self.send_append(l, from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Net;

    fn put(term: u64, k: u32) -> Entry {
        Entry {
            term,
            cmd: Cmd::Put(k, k),
        }
    }

    #[test]
    fn a_voter_refuses_a_candidate_whose_log_is_behind() {
        let mut s = Sim::new(1, Net::calm());
        s.nodes[0].p.log = vec![put(1, 1), put(2, 2)];
        let vote = |last_idx, last_term| Msg::RequestVote {
            term: 3,
            cand: 1,
            last_idx,
            last_term,
        };
        s.handle(0, 1, vote(5, 1)); // longer, but its last term is older
        assert_eq!(s.nodes[0].p.voted_for, None);
        s.handle(0, 1, vote(2, 2)); // as up to date as the voter
        assert_eq!(s.nodes[0].p.voted_for, Some(1));
    }

    #[test]
    fn the_broken_voter_grants_anyway() {
        let mut s = Sim::new(1, Net::calm());
        s.bug_ignore_log_check = true;
        s.nodes[0].p.log = vec![put(1, 1), put(2, 2)];
        s.handle(
            0,
            1,
            Msg::RequestVote {
                term: 3,
                cand: 1,
                last_idx: 5,
                last_term: 1,
            },
        );
        assert_eq!(s.nodes[0].p.voted_for, Some(1));
    }

    #[test]
    fn a_delayed_duplicate_append_never_truncates_good_entries() {
        let mut s = Sim::new(1, Net::calm());
        let append = |entries: Vec<Entry>| Msg::Append {
            term: 1,
            prev_idx: 0,
            prev_term: 0,
            entries,
            commit: 0,
        };
        s.handle(0, 1, append(vec![put(1, 1), put(1, 2), put(1, 3)]));
        s.handle(0, 1, append(vec![put(1, 1)])); // an old copy arrives late
        assert_eq!(s.nodes[0].last_index(), 3);
        s.handle(
            0,
            1,
            Msg::Append {
                term: 2,
                prev_idx: 1,
                prev_term: 1,
                entries: vec![put(2, 9)],
                commit: 0,
            },
        );
        assert_eq!(
            s.nodes[0].p.log,
            vec![put(1, 1), put(2, 9)],
            "only the conflicting suffix is replaced"
        );
    }

    #[test]
    fn a_leader_commits_only_entries_of_its_own_term_by_counting() {
        let mut s = Sim::new(1, Net::calm());
        s.nodes[0].p.term = 3;
        s.nodes[0].p.log = vec![put(2, 1)];
        s.nodes[0].role = Role::Leader;
        s.nodes[0].match_index = [1; N]; // everyone holds the term-2 entry
        s.advance_commit(0);
        assert_eq!(
            s.nodes[0].commit, 0,
            "an old-term entry on a majority is not committed by counting (Figure 8)"
        );
        s.nodes[0].p.log.push(put(3, 2));
        s.nodes[0].match_index = [2, 2, 2, 0, 0];
        s.advance_commit(0);
        assert_eq!(
            s.nodes[0].commit, 2,
            "a current-term entry commits, and the older one with it"
        );
    }
}
