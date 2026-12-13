//! One replica of one Raft group: elections, replication, joint-consensus membership, compaction and snapshots.

use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub const HEARTBEAT: u64 = 5;
pub const ELECT_MIN: u64 = 20;
pub const ELECT_SPAN: u64 = 20;
/// Entries per AppendEntries message.
pub const BATCH: usize = 8;
/// A range created by a split starts as a snapshot at this index and term (CockroachDB uses the same trick). A replica
/// that was NOT created by the split has last index 0, so the leader must send it a snapshot. Without this a replica
/// would take the log from index 1 and miss the data the split handed over.
pub const INIT_INDEX: Index = 10;
pub const INIT_TERM: Term = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Follower,
    Candidate,
    Leader,
}

/// The switches that let a test turn one rule off and watch the checker object.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// Change membership through a joint configuration (true) or switch straight to the new set (false: unsafe).
    pub joint: bool,
    /// Ignore a vote request while a leader was heard from recently (true), or let it depose the leader (false).
    pub sticky: bool,
    /// Take a snapshot and drop the log when this many entries were applied since the last one. 0 = never.
    pub snap_threshold: u64,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { joint: true, sticky: true, snap_threshold: 16 }
    }
}

/// What a node tells its store about. The store creates and removes groups.
#[derive(Debug)]
pub enum Event {
    /// The split at `at` was applied: the range `right` now exists with these keys and this configuration.
    Split { right: RangeId, start: u64, end: u64, data: BTreeMap<u64, u64>, config: Config },
    /// A committed configuration no longer contains this node.
    Removed,
}

pub struct Node {
    pub id: NodeId,
    pub range: RangeId,
    pub opts: Opts,
    // Persistent: survives a crash.
    pub term: Term,
    pub voted_for: Option<NodeId>,
    pub log: Vec<Entry>, // entries after snap.index
    pub snap: Snapshot,
    // Volatile: rebuilt after a crash.
    pub role: Role,
    pub leader: Option<NodeId>,
    pub commit: Index,
    pub applied: Index,
    pub sm: Sm,
    pub outcomes: BTreeMap<Index, (Term, bool)>,
    votes: BTreeSet<NodeId>,
    pub next: BTreeMap<NodeId, Index>,
    pub matched: BTreeMap<NodeId, Index>,
    pub learners: BTreeSet<NodeId>,
    elapsed: u64,
    timeout: u64,
    heartbeat: u64,
    pub since_leader: u64,
    rng: Rng,
    pub out: Vec<(NodeId, Msg)>,
    pub events: Vec<Event>,
    pub snapshots_taken: u64,
    pub snapshots_installed: u64,
    pub elections_won: u64,
}

impl Node {
    fn with_snapshot(id: NodeId, range: RangeId, snap: Snapshot, term: Term, opts: Opts) -> Node {
        let mut rng = Rng::new(((range as u64) << 32 | id as u64) + 0x51ed);
        let timeout = ELECT_MIN + rng.range(0, ELECT_SPAN);
        Node {
            id,
            range,
            opts,
            term,
            voted_for: None,
            log: Vec::new(),
            sm: Sm::from_snapshot(&snap),
            commit: snap.index,
            applied: snap.index,
            snap,
            role: Role::Follower,
            leader: None,
            outcomes: BTreeMap::new(),
            votes: BTreeSet::new(),
            next: BTreeMap::new(),
            matched: BTreeMap::new(),
            learners: BTreeSet::new(),
            elapsed: 0,
            timeout,
            heartbeat: 0,
            since_leader: u64::MAX / 2,
            rng,
            out: Vec::new(),
            events: Vec::new(),
            snapshots_taken: 0,
            snapshots_installed: 0,
            elections_won: 0,
        }
    }

    /// A member of a range that exists from the start, owning `[start, end)`. It starts as a snapshot at INIT_INDEX too.
    pub fn new(id: NodeId, range: RangeId, config: Config, start: u64, end: u64, opts: Opts) -> Node {
        let snap = Snapshot { index: INIT_INDEX, term: INIT_TERM, config, start, end, data: BTreeMap::new() };
        Node::with_snapshot(id, range, snap, INIT_TERM, opts)
    }

    /// A replica that knows nothing yet: created when a message for an unknown range arrives. It has no configuration, so
    /// it never campaigns, and its last index is 0, below INIT_INDEX, so the leader must send it a snapshot.
    pub fn blank(id: NodeId, range: RangeId, opts: Opts) -> Node {
        let snap = Snapshot { index: 0, term: 0, config: Config::default(), start: 0, end: 0, data: BTreeMap::new() };
        Node::with_snapshot(id, range, snap, 0, opts)
    }

    /// A replica of the right-hand range of a split.
    pub fn from_split(id: NodeId, range: RangeId, config: Config, start: u64, end: u64, data: BTreeMap<u64, u64>, opts: Opts) -> Node {
        let snap = Snapshot { index: INIT_INDEX, term: INIT_TERM, config, start, end, data };
        Node::with_snapshot(id, range, snap, INIT_TERM, opts)
    }

    pub fn is_blank(&self) -> bool {
        self.snap.index == 0
    }

    // ---- the log -------------------------------------------------------------------------------------------------

    pub fn last_index(&self) -> Index {
        self.snap.index + self.log.len() as Index
    }
    pub fn last_term(&self) -> Term {
        self.log.last().map_or(self.snap.term, |e| e.term)
    }
    pub fn entry(&self, i: Index) -> Option<&Entry> {
        if i <= self.snap.index || i > self.last_index() {
            return None;
        }
        self.log.get((i - self.snap.index - 1) as usize)
    }
    pub fn term_at(&self, i: Index) -> Option<Term> {
        if i == self.snap.index { Some(self.snap.term) } else { self.entry(i).map(|e| e.term) }
    }
    /// The configuration in force: the LAST configuration entry in the log, committed or not.
    pub fn config(&self) -> Config {
        self.config_at(self.last_index())
    }
    fn config_at(&self, upto: Index) -> Config {
        for e in self.log.iter().rev() {
            if e.index <= upto
                && let Payload::Config(c) = &e.payload {
                    return c.clone();
                }
        }
        self.snap.config.clone()
    }
    fn config_index(&self) -> Index {
        for e in self.log.iter().rev() {
            if let Payload::Config(_) = e.payload {
                return e.index;
            }
        }
        self.snap.index
    }
    /// Is the configuration in force already committed? Only then may another change begin.
    pub fn config_committed(&self) -> bool {
        self.config_index() <= self.commit
    }
    fn is_voter(&self) -> bool {
        self.config().contains(self.id)
    }

    fn send(&mut self, to: NodeId, msg: Msg) {
        self.out.push((to, msg));
    }
    fn reset_timer(&mut self) {
        self.elapsed = 0;
        self.timeout = ELECT_MIN + self.rng.range(0, ELECT_SPAN);
    }

    // ---- time ----------------------------------------------------------------------------------------------------

    pub fn tick(&mut self) {
        self.since_leader = self.since_leader.saturating_add(1);
        if self.role == Role::Leader {
            self.housekeeping();
            self.heartbeat += 1;
            if self.heartbeat >= HEARTBEAT {
                self.heartbeat = 0;
                self.broadcast();
            }
        } else {
            self.elapsed += 1;
            if self.elapsed >= self.timeout && self.is_voter() {
                self.campaign(false);
            }
        }
    }

    /// Start an election now. `force` is a leadership transfer: voters skip the "heard from a leader" refusal.
    pub fn campaign(&mut self, force: bool) {
        self.term += 1;
        self.role = Role::Candidate;
        self.voted_for = Some(self.id);
        self.votes = BTreeSet::from([self.id]);
        self.leader = None;
        self.reset_timer();
        let cfg = self.config();
        if cfg.quorum(|i| self.votes.contains(&i)) {
            self.become_leader();
            return;
        }
        let (term, last_index, last_term) = (self.term, self.last_index(), self.last_term());
        for p in cfg.all() {
            if p != self.id {
                self.send(p, Msg::Vote { term, last_index, last_term, force });
            }
        }
    }

    fn become_leader(&mut self) {
        self.role = Role::Leader;
        self.leader = Some(self.id);
        self.elections_won += 1;
        self.next.clear();
        self.matched.clear();
        self.heartbeat = 0;
        // The no-op lets the new leader commit entries of earlier terms indirectly (Figure 8 of the paper) and proves it
        // has committed something in its own term, which a configuration change requires.
        self.append_local(Payload::Noop);
        self.broadcast();
    }

    fn step_down(&mut self, term: Term) {
        if term > self.term {
            self.term = term;
            self.voted_for = None;
        }
        self.role = Role::Follower;
        self.leader = None;
        self.reset_timer();
    }

    // ---- proposing -----------------------------------------------------------------------------------------------

    fn append_local(&mut self, payload: Payload) -> Index {
        let index = self.last_index() + 1;
        self.log.push(Entry { term: self.term, index, payload });
        self.advance_commit();
        index
    }

    /// Ask the leader to replicate a command. Returns where it landed; the outcome shows in `outcomes` once applied.
    pub fn propose(&mut self, payload: Payload) -> Result<(Index, Term), Option<NodeId>> {
        if self.role != Role::Leader {
            return Err(self.leader);
        }
        let i = self.append_local(payload);
        self.broadcast();
        Ok((i, self.term))
    }

    /// Start replicating to a node that is not a voter yet, so that it can catch up before it counts for anything.
    pub fn add_learner(&mut self, id: NodeId) {
        if self.role == Role::Leader && !self.config().contains(id) {
            self.learners.insert(id);
        }
    }

    /// Change the voter set. One change at a time, and only after this leader committed something in its own term.
    pub fn propose_config(&mut self, new: &[NodeId]) -> Result<Index, &'static str> {
        if self.role != Role::Leader {
            return Err("not the leader");
        }
        if !self.config_committed() {
            return Err("a configuration change is already in flight");
        }
        if self.term_at(self.commit) != Some(self.term) {
            return Err("this leader has committed nothing in its term yet");
        }
        let cur = self.config();
        let target: BTreeSet<NodeId> = new.iter().copied().collect();
        let cfg = if self.opts.joint {
            Config { voters: target, outgoing: cur.voters }
        } else {
            Config { voters: target, outgoing: BTreeSet::new() } // UNSAFE: no overlap with the old majority is guaranteed
        };
        let i = self.append_local(Payload::Config(cfg));
        self.broadcast();
        Ok(i)
    }

    // ---- replication ---------------------------------------------------------------------------------------------

    fn peers(&self) -> BTreeSet<NodeId> {
        let mut p = self.config().all();
        p.extend(self.learners.iter().copied());
        p.remove(&self.id);
        p
    }

    fn broadcast(&mut self) {
        for p in self.peers() {
            self.send_append(p);
        }
    }

    fn send_append(&mut self, peer: NodeId) {
        let last = self.last_index();
        let next = (*self.next.entry(peer).or_insert(last + 1)).min(last + 1).max(1);
        self.next.insert(peer, next);
        if next <= self.snap.index {
            // The entries this follower needs were compacted away: send the state instead.
            let snap = Box::new(self.snap.clone());
            self.send(peer, Msg::Snap { term: self.term, snap });
            return;
        }
        let prev_index = next - 1;
        let prev_term = self.term_at(prev_index).expect("prev is at or after the snapshot");
        let from = (next - self.snap.index - 1) as usize;
        let entries: Vec<Entry> = self.log[from..].iter().take(BATCH).cloned().collect();
        let msg = Msg::Append { term: self.term, prev_index, prev_term, entries, commit: self.commit };
        self.send(peer, msg);
    }

    fn advance_commit(&mut self) {
        if self.role != Role::Leader {
            return;
        }
        let cfg = self.config();
        let mut n = self.last_index();
        while n > self.commit {
            // Only an entry of the leader's own term is counted directly.
            if self.term_at(n) == Some(self.term) {
                let ok = |id: NodeId| if id == self.id { true } else { self.matched.get(&id).copied().unwrap_or(0) >= n };
                if cfg.quorum(ok) {
                    self.commit = n;
                    break;
                }
            }
            n -= 1;
        }
        self.apply();
    }

    /// The leader's chores: finish a joint change, and let the node know it can stop leading.
    fn housekeeping(&mut self) {
        let cfg = self.config();
        if self.role == Role::Leader && cfg.is_joint() && self.config_committed() && self.opts.joint {
            // The joint configuration is committed; now leave it by appending the plain new configuration.
            let simple = Config { voters: cfg.voters, outgoing: BTreeSet::new() };
            self.append_local(Payload::Config(simple));
            self.broadcast();
        }
    }

    // ---- messages ------------------------------------------------------------------------------------------------

    pub fn handle(&mut self, from: NodeId, msg: Msg) {
        let mt = msg.term();
        if let Msg::Vote { force, .. } = &msg {
            // Leader stickiness. A node that was removed never hears the new configuration, times out and campaigns with
            // ever higher terms. If voters answered it, each campaign would depose a healthy leader.
            if mt > self.term && self.opts.sticky && !*force && (self.role == Role::Leader || self.since_leader < ELECT_MIN) {
                return;
            }
        }
        if mt > self.term {
            self.step_down(mt);
        }
        if mt < self.term {
            let term = self.term;
            match msg {
                Msg::Vote { .. } => self.send(from, Msg::VoteReply { term, granted: false }),
                Msg::Append { .. } => self.send(from, Msg::AppendReply { term, ok: false, matched: 0, hint: 0 }),
                Msg::Snap { .. } => self.send(from, Msg::SnapReply { term, matched: 0 }),
                _ => {}
            }
            return;
        }
        match msg {
            Msg::Vote { last_index, last_term, .. } => {
                let up_to_date = (last_term, last_index) >= (self.last_term(), self.last_index());
                // A blank replica has an empty log, so every candidate looks up to date to it; and it may be a store that was
                // removed and wiped, having forgotten entries it once acknowledged. It must not vote until a snapshot or
                // the log makes it a real replica.
                let granted = !self.is_blank() && up_to_date && self.voted_for.is_none_or(|v| v == from);
                if granted {
                    self.voted_for = Some(from);
                    self.reset_timer();
                }
                let term = self.term;
                self.send(from, Msg::VoteReply { term, granted });
            }
            Msg::VoteReply { granted, .. } => {
                if self.role == Role::Candidate && granted {
                    self.votes.insert(from);
                    if self.config().quorum(|i| self.votes.contains(&i)) {
                        self.become_leader();
                    }
                }
            }
            Msg::Append { prev_index, prev_term, entries, commit, .. } => {
                self.heard_from_leader(from);
                self.on_append(from, prev_index, prev_term, entries, commit);
            }
            Msg::AppendReply { ok, matched, hint, .. } => {
                if self.role != Role::Leader {
                    return;
                }
                if ok {
                    let m = self.matched.entry(from).or_insert(0);
                    *m = (*m).max(matched);
                    let m = *m;
                    let n = self.next.entry(from).or_insert(0);
                    *n = (*n).max(m + 1);
                    self.advance_commit();
                    if self.next[&from] <= self.last_index() {
                        self.send_append(from);
                    }
                } else {
                    self.next.insert(from, (hint + 1).max(1));
                    self.send_append(from);
                }
            }
            Msg::Snap { snap, .. } => {
                self.heard_from_leader(from);
                self.on_snapshot(from, *snap);
            }
            Msg::SnapReply { matched, .. } => {
                if self.role == Role::Leader {
                    let m = self.matched.entry(from).or_insert(0);
                    *m = (*m).max(matched);
                    let m = *m;
                    self.next.insert(from, m + 1);
                    self.advance_commit();
                    self.send_append(from);
                }
            }
        }
    }

    fn heard_from_leader(&mut self, from: NodeId) {
        if self.role != Role::Follower {
            self.role = Role::Follower;
        }
        self.leader = Some(from);
        self.since_leader = 0;
        self.reset_timer();
    }

    fn on_append(&mut self, from: NodeId, mut prev_index: Index, mut prev_term: Term, mut entries: Vec<Entry>, leader_commit: Index) {
        let term = self.term;
        if prev_index < self.snap.index {
            // Part of the message is older than our snapshot; everything in the snapshot is committed, so skip it.
            let gap = (self.snap.index - prev_index) as usize;
            if entries.len() <= gap {
                self.send(from, Msg::AppendReply { term, ok: true, matched: self.snap.index, hint: 0 });
                return;
            }
            entries.drain(..gap);
            prev_index = self.snap.index;
            prev_term = self.snap.term;
        }
        if self.term_at(prev_index) != Some(prev_term) {
            // The consistency check failed: tell the leader where to back up to.
            let hint = if prev_index > self.last_index() { self.last_index() } else { prev_index - 1 };
            self.send(from, Msg::AppendReply { term, ok: false, matched: 0, hint });
            return;
        }
        let mut idx = prev_index;
        for e in entries {
            idx += 1;
            match self.term_at(idx) {
                Some(t) if t == e.term => {} // already have it: a delayed duplicate must not truncate anything
                Some(_) => {
                    assert!(idx > self.commit, "a leader asked to overwrite a committed entry");
                    self.log.truncate((idx - self.snap.index - 1) as usize);
                    self.log.push(e);
                }
                None => self.log.push(e),
            }
        }
        if leader_commit > self.commit {
            self.commit = leader_commit.min(idx);
        }
        self.apply();
        self.send(from, Msg::AppendReply { term, ok: true, matched: idx, hint: 0 });
    }

    fn on_snapshot(&mut self, from: NodeId, snap: Snapshot) {
        let term = self.term;
        if snap.index <= self.commit {
            self.send(from, Msg::SnapReply { term, matched: self.commit });
            return;
        }
        if self.term_at(snap.index) == Some(snap.term) {
            // We have the entry the snapshot ends at: keep the entries after it.
            self.log.drain(..(snap.index - self.snap.index) as usize);
        } else {
            self.log.clear();
        }
        self.sm = Sm::from_snapshot(&snap);
        self.commit = snap.index;
        self.applied = snap.index;
        self.outcomes.clear();
        let matched = snap.index;
        self.snap = snap;
        self.snapshots_installed += 1;
        self.send(from, Msg::SnapReply { term, matched });
    }

    // ---- applying and compacting ---------------------------------------------------------------------------------

    fn apply(&mut self) {
        while self.applied < self.commit {
            let i = self.applied + 1;
            let e = self.entry(i).expect("committed entries are in the log").clone();
            self.applied = i;
            match e.payload {
                Payload::Noop => {}
                Payload::Put { key, val } => {
                    let ok = self.sm.put(key, val);
                    self.outcomes.insert(i, (e.term, ok));
                }
                Payload::Config(c) => {
                    if !c.is_joint() && !c.voters.contains(&self.id) && self.config_index() <= i && self.config_at(i - 1).contains(self.id) {
                        // The new configuration is committed and we just left it (a learner never was in one, so it stays): a leader steps down, any node leaves.
                        if self.role == Role::Leader {
                            self.role = Role::Follower;
                            self.leader = None;
                        }
                        self.events.push(Event::Removed);
                    }
                }
                Payload::Split { at, right } => {
                    let fits = self.sm.start < at && at < self.sm.end;
                    if fits {
                        let data = self.sm.data.split_off(&at);
                        let end = self.sm.end;
                        self.sm.end = at;
                        let config = self.config_at(i);
                        self.events.push(Event::Split { right, start: at, end, data, config });
                    }
                    self.outcomes.insert(i, (e.term, fits));
                }
            }
        }
        self.maybe_compact();
    }

    fn maybe_compact(&mut self) {
        let t = self.opts.snap_threshold;
        if t == 0 || self.applied - self.snap.index < t {
            return;
        }
        let idx = self.applied;
        let term = self.term_at(idx).expect("applied entries have a term");
        let config = self.config_at(idx);
        let drop = (idx - self.snap.index) as usize;
        self.snap = Snapshot { index: idx, term, config, start: self.sm.start, end: self.sm.end, data: self.sm.data.clone() };
        self.log.drain(..drop);
        self.snapshots_taken += 1;
    }

    /// A crash: keep term, vote, log and snapshot; lose everything else. The state machine is rebuilt from the snapshot
    /// and the log entries are applied again as the leader reports the commit index.
    pub fn restart(&mut self) {
        self.role = Role::Follower;
        self.leader = None;
        self.commit = self.snap.index;
        self.applied = self.snap.index;
        self.sm = Sm::from_snapshot(&self.snap);
        self.votes.clear();
        self.next.clear();
        self.matched.clear();
        self.learners.clear();
        self.outcomes.clear();
        self.out.clear();
        self.events.clear();
        self.since_leader = u64::MAX / 2;
        self.reset_timer();
    }
}
