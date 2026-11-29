//! What the simulated world is made of: log entries, the durable state on a node's disk, messages and events, a node's
//! volatile and durable state, one recorded client operation (`HOp`), a client's retry state and a run's report.

use std::collections::{BTreeMap, BTreeSet};

use crate::plan::Ext;
use crate::{CLIENT_ATTEMPTS, N, NONE, PROBE};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) term: u64,
    pub(crate) op: Option<usize>, // None = leader no-op
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Durable {
    pub(crate) term: u64,
    pub(crate) voted: Option<usize>,
    pub(crate) log: Vec<Entry>,
}

#[derive(Clone, Debug)]
pub(crate) enum Msg {
    ReqVote {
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
        leader: usize,
        prev_idx: usize,
        prev_term: u64,
        entries: Vec<Entry>,
        commit: usize,
    },
    AppendResp {
        term: u64,
        success: bool,
        match_idx: usize,
    },
    Client {
        op: usize,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum Res {
    Ok,
    Val(Option<i64>),
    NotLeader(usize),
}
pub(crate) enum Ev {
    Deliver {
        to: usize,
        from: usize,
        msg: Msg,
    },
    Tick {
        node: usize,
        epoch: u64,
    },
    FsyncDone {
        node: usize,
        epoch: u64,
        ticket: u64,
    },
    Ext(Ext),
    Restart {
        node: usize,
    },
    ClientStart {
        op: usize,
    },
    ClientTimeout {
        op: usize,
        attempt: u32,
    },
    ClientReply {
        op: usize,
        res: Res,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Role {
    Follower,
    Candidate,
    Leader,
}

pub(crate) struct Node {
    pub(crate) up: bool,
    pub(crate) epoch: u64,
    pub(crate) role: Role,
    pub(crate) term: u64,
    pub(crate) voted: Option<usize>,
    pub(crate) log: Vec<Entry>,
    pub(crate) commit: usize,
    pub(crate) applied: usize,
    pub(crate) kv: BTreeMap<u32, i64>,
    pub(crate) applied_ops: BTreeSet<usize>,
    pub(crate) votes: BTreeSet<usize>,
    pub(crate) next_idx: [usize; N],
    pub(crate) match_idx: [usize; N],
    pub(crate) election_deadline: u64,
    pub(crate) next_hb: u64,
    pub(crate) leader_hint: usize,
    pub(crate) pending: BTreeMap<usize, usize>, // log index -> op id (leader only)
    pub(crate) deferred: Vec<(u64, usize, Msg)>, // (fsync ticket, to, message)
    pub(crate) last_ticket: u64,
    pub(crate) durable_ticket: u64,
    // the disk
    pub(crate) disk: Durable,
    pub(crate) inflight: Vec<(u64, Durable)>,
}

impl Node {
    pub(crate) fn new() -> Node {
        Node {
            up: true,
            epoch: 0,
            role: Role::Follower,
            term: 0,
            voted: None,
            log: vec![],
            commit: 0,
            applied: 0,
            kv: BTreeMap::new(),
            applied_ops: BTreeSet::new(),
            votes: BTreeSet::new(),
            next_idx: [1; N],
            match_idx: [0; N],
            election_deadline: 0,
            next_hb: 0,
            leader_hint: NONE,
            pending: BTreeMap::new(),
            deferred: vec![],
            last_ticket: 0,
            durable_ticket: 0,
            disk: Durable::default(),
            inflight: vec![],
        }
    }
    pub(crate) fn last_idx(&self) -> usize {
        self.log.len()
    }
    pub(crate) fn last_term(&self) -> u64 {
        self.log.last().map_or(0, |e| e.term)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HOp {
    pub(crate) key: u32,
    pub(crate) put: Option<i64>,
    pub(crate) started: u64, // tick, only for reporting latency
    /// Event numbers, not ticks: two events in one tick still happen one after the other, and the checker needs that order.
    pub(crate) invoke: u64,
    pub(crate) ret: Option<u64>,
    pub(crate) done_at: u64,             // tick of the reply
    pub(crate) got: Option<Option<i64>>, // completed GET result
}

impl Client {
    /// An ordinary client has a finite retry budget. The liveness probe has none: liveness means "the write EVENTUALLY
    /// completes" and its only deadline is T_STOP. A retry budget is client policy, and legitimate split votes can outlast it.
    pub(crate) fn exhausted(&self, op: usize) -> bool {
        op != PROBE && self.attempt >= CLIENT_ATTEMPTS
    }
}

pub(crate) struct Client {
    pub(crate) hint: usize,
    pub(crate) attempt: u32,
    pub(crate) done: bool,
    pub(crate) gave_up: bool,
}

pub(crate) struct Report {
    pub(crate) violation: Option<String>,
    pub(crate) lin_ok: bool,
    pub(crate) liveness_ok: bool,
    pub(crate) hash: u64,
    pub(crate) trace: Vec<String>,
    pub(crate) completed: usize,
    pub(crate) indeterminate: usize,
    pub(crate) committed_entries: usize,
    pub(crate) buggify_hits: u64,
    pub(crate) probe_latency: Option<u64>,
}

impl Report {
    pub(crate) fn failed(&self) -> bool {
        self.violation.is_some() || !self.lin_ok
    }
}
