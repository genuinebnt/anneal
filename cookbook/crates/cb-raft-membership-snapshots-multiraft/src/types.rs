//! The data every node keeps and the messages they send.

use std::collections::{BTreeMap, BTreeSet};

pub type NodeId = u32;
pub type RangeId = u32;
pub type Term = u64;
pub type Index = u64;

/// A cluster configuration. `outgoing` is empty in a normal configuration. During a membership change it holds the OLD
/// voters, and then every decision (an election, a commit) needs a majority of `voters` AND a majority of `outgoing`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Config {
    pub voters: BTreeSet<NodeId>,
    pub outgoing: BTreeSet<NodeId>,
}

impl Config {
    pub fn simple(ids: &[NodeId]) -> Config {
        Config { voters: ids.iter().copied().collect(), outgoing: BTreeSet::new() }
    }
    pub fn is_joint(&self) -> bool {
        !self.outgoing.is_empty()
    }
    pub fn contains(&self, id: NodeId) -> bool {
        self.voters.contains(&id) || self.outgoing.contains(&id)
    }
    pub fn all(&self) -> BTreeSet<NodeId> {
        self.voters.union(&self.outgoing).copied().collect()
    }
    /// Does the set of nodes for which `ok` is true form a quorum? A joint configuration needs both majorities.
    pub fn quorum(&self, ok: impl Fn(NodeId) -> bool) -> bool {
        let majority = |set: &BTreeSet<NodeId>| !set.is_empty() && set.iter().filter(|i| ok(**i)).count() * 2 > set.len();
        majority(&self.voters) && (self.outgoing.is_empty() || majority(&self.outgoing))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Noop,
    Put { key: u64, val: u64 },
    /// A new configuration. It takes effect on a node the moment the entry is in its log, committed or not.
    Config(Config),
    /// Cut the range in two at `at`: keys `>= at` go to the new range `right`.
    Split { at: u64, right: RangeId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub term: Term,
    pub index: Index,
    pub payload: Payload,
}

/// Everything a replica needs in place of the log up to `index`: the state, the key bounds and the configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub index: Index,
    pub term: Term,
    pub config: Config,
    pub start: u64,
    pub end: u64,
    pub data: BTreeMap<u64, u64>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Vote { term: Term, last_index: Index, last_term: Term, force: bool },
    VoteReply { term: Term, granted: bool },
    Append { term: Term, prev_index: Index, prev_term: Term, entries: Vec<Entry>, commit: Index },
    AppendReply { term: Term, ok: bool, matched: Index, hint: Index },
    Snap { term: Term, snap: Box<Snapshot> },
    SnapReply { term: Term, matched: Index },
}

impl Msg {
    pub fn term(&self) -> Term {
        match self {
            Msg::Vote { term, .. }
            | Msg::VoteReply { term, .. }
            | Msg::Append { term, .. }
            | Msg::AppendReply { term, .. }
            | Msg::Snap { term, .. }
            | Msg::SnapReply { term, .. } => *term,
        }
    }
}

/// A message on the wire. `range` says which Raft group on the destination store it belongs to.
#[derive(Clone, Debug)]
pub struct Envelope {
    pub from: NodeId,
    pub to: NodeId,
    pub range: RangeId,
    pub msg: Msg,
}

/// The replicated state machine of one range: the keys in `[start, end)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sm {
    pub start: u64,
    pub end: u64,
    pub data: BTreeMap<u64, u64>,
}

impl Sm {
    pub fn from_snapshot(s: &Snapshot) -> Sm {
        Sm { start: s.start, end: s.end, data: s.data.clone() }
    }
    pub fn owns(&self, key: u64) -> bool {
        self.start <= key && key < self.end
    }
    /// A write outside the range is refused. The check runs when the entry is APPLIED, at one fixed place in the log, so
    /// every replica agrees on it even if a split committed between the client's lookup and the write.
    pub fn put(&mut self, key: u64, val: u64) -> bool {
        if !self.owns(key) {
            return false;
        }
        self.data.insert(key, val);
        true
    }
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325 ^ self.start.rotate_left(7) ^ self.end;
        for (k, v) in &self.data {
            for x in [*k, *v] {
                h = (h ^ x).wrapping_mul(0x100000001b3);
            }
        }
        h
    }
}

/// A small seeded generator (xorshift64*), so that every schedule is replayed exactly from its seed.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    /// A number in `lo..hi`.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next_u64() % (hi - lo)
    }
    pub fn pct(&mut self, p: u64) -> bool {
        self.next_u64() % 100 < p
    }
}
