//! What a node is made of. `Persist` is what Raft must write to stable storage before it answers any RPC; everything
//! else in `Node` is volatile and rebuilt after a restart. The log is 1-based in the paper, so `log[i - 1]` is index i.

use std::collections::{BTreeMap, BTreeSet};

use crate::N;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cmd {
    Noop,
    Put(u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) term: u64,
    pub(crate) cmd: Cmd,
}

#[derive(Clone, Debug)]
pub(crate) enum Msg {
    RequestVote {
        term: u64,
        cand: usize,
        last_idx: usize,
        last_term: u64,
    },
    VoteResp {
        term: u64,
        granted: bool,
    },
    Append {
        term: u64,
        prev_idx: usize,
        prev_term: u64,
        entries: Vec<Entry>,
        commit: usize,
    },
    AppendResp {
        term: u64,
        ok: bool,
        match_idx: usize,
        hint: usize,
    },
}

impl Msg {
    pub(crate) fn term(&self) -> u64 {
        match self {
            Msg::RequestVote { term, .. }
            | Msg::VoteResp { term, .. }
            | Msg::Append { term, .. }
            | Msg::AppendResp { term, .. } => *term,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Follower,
    Candidate,
    Leader,
}

/// What Raft requires to be on stable storage BEFORE answering any RPC. Everything else in `Node` is volatile.
#[derive(Default)]
pub(crate) struct Persist {
    pub(crate) term: u64,
    pub(crate) voted_for: Option<usize>,
    /// 1-based in the paper; `log[i - 1]` is index i here.
    pub(crate) log: Vec<Entry>,
}

pub(crate) struct Node {
    pub(crate) up: bool,
    pub(crate) incarnation: u32,
    pub(crate) p: Persist,
    // ---- volatile: rebuilt after a restart
    pub(crate) role: Role,
    pub(crate) votes: BTreeSet<usize>,
    pub(crate) commit: usize,
    pub(crate) applied: Vec<Entry>,
    pub(crate) kv: BTreeMap<u32, u32>,
    pub(crate) next_index: [usize; N],
    pub(crate) match_index: [usize; N],
    /// Invalidates stale timer events (a timer is "cancelled" by bumping this).
    pub(crate) epoch: u64,
}

impl Node {
    pub(crate) fn new() -> Node {
        let (p, role, votes) = (Persist::default(), Role::Follower, BTreeSet::new());
        Node {
            up: true,
            incarnation: 0,
            p,
            role,
            votes,
            commit: 0,
            applied: vec![],
            kv: BTreeMap::new(),
            next_index: [1; N],
            match_index: [0; N],
            epoch: 0,
        }
    }
    pub(crate) fn last_index(&self) -> usize {
        self.p.log.len()
    }
    pub(crate) fn term_at(&self, i: usize) -> u64 {
        if i == 0 { 0 } else { self.p.log[i - 1].term }
    }
    pub(crate) fn last_term(&self) -> u64 {
        self.term_at(self.last_index())
    }
    /// Apply committed entries in order. The state machine only ever sees the committed prefix.
    pub(crate) fn apply(&mut self) {
        while self.applied.len() < self.commit {
            let e = self.p.log[self.applied.len()].clone();
            if let Cmd::Put(k, v) = e.cmd {
                self.kv.insert(k, v);
            }
            self.applied.push(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_zero_has_term_zero_and_the_log_is_one_based() {
        let mut n = Node::new();
        assert_eq!((n.last_index(), n.last_term(), n.term_at(0)), (0, 0, 0));
        n.p.log.push(Entry {
            term: 3,
            cmd: Cmd::Noop,
        });
        assert_eq!((n.last_index(), n.last_term(), n.term_at(1)), (1, 3, 3));
    }

    #[test]
    fn the_state_machine_sees_only_the_committed_prefix() {
        let mut n = Node::new();
        for k in 0..3 {
            n.p.log.push(Entry {
                term: 1,
                cmd: Cmd::Put(k, k * 10),
            });
        }
        n.commit = 2;
        n.apply();
        assert_eq!(n.applied.len(), 2);
        assert_eq!(n.kv, BTreeMap::from([(0, 0), (1, 10)]));
    }
}
