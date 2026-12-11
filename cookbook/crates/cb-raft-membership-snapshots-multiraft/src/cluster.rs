//! The simulated cluster: stores that each host one replica of several ranges, a lossy network, crashes, partitions and a
//! client. Everything is driven one tick at a time from a seeded generator, and the safety invariants are checked after
//! every event.

use crate::node::*;
use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};

/// A store is one machine. It hosts one Raft group per range it holds a replica of.
pub struct Store {
    pub id: NodeId,
    pub groups: BTreeMap<RangeId, Node>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum PutResult {
    Acked,
    /// The range refused it when applying: the key was no longer in the range. Never applied anywhere.
    WrongRange,
    NoLeader,
    /// The outcome is unknown: the write may still commit later, or never.
    TimedOut,
}

#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub messages: u64,
    pub dropped: u64,
    pub snapshot_messages: u64,
}

/// What the client was told, kept to check that nothing acknowledged is ever lost.
#[derive(Default)]
pub struct Ledger {
    pub acked: BTreeMap<u64, u64>,
    pub maybe: BTreeMap<u64, BTreeSet<u64>>,
}

pub struct Cluster {
    pub now: u64,
    pub rng: Rng,
    pub opts: Opts,
    pub stores: BTreeMap<NodeId, Store>,
    net: BTreeMap<(u64, u64), Envelope>,
    seq: u64,
    pub down: BTreeSet<NodeId>,
    side: BTreeMap<NodeId, u8>,
    pub drop_pct: u64,
    pub stats: Stats,
    pub next_range: RangeId,
    next_val: u64,
    pub ledger: Ledger,
    // the checker's memory
    pub violations: Vec<String>,
    leaders_seen: BTreeMap<(RangeId, Term), NodeId>,
    committed: BTreeMap<(RangeId, Index), (Term, Payload)>,
    checked: BTreeMap<(NodeId, RangeId), Index>,
    states: BTreeMap<(RangeId, Index), u64>,
}

pub const KEY_MAX: u64 = u64::MAX;

impl Cluster {
    /// `stores` machines exist; range 1 covers every key and is replicated on `voters`.
    pub fn new(seed: u64, stores: &[NodeId], voters: &[NodeId], opts: Opts) -> Cluster {
        let mut c = Cluster {
            now: 0,
            rng: Rng::new(seed),
            opts,
            stores: BTreeMap::new(),
            net: BTreeMap::new(),
            seq: 0,
            down: BTreeSet::new(),
            side: BTreeMap::new(),
            drop_pct: 0,
            stats: Stats::default(),
            next_range: 2,
            next_val: 1,
            ledger: Ledger::default(),
            violations: Vec::new(),
            leaders_seen: BTreeMap::new(),
            committed: BTreeMap::new(),
            checked: BTreeMap::new(),
            states: BTreeMap::new(),
        };
        for &id in stores {
            let mut st = Store { id, groups: BTreeMap::new() };
            if voters.contains(&id) {
                st.groups.insert(1, Node::new(id, 1, Config::simple(voters), 0, KEY_MAX, opts));
            }
            c.stores.insert(id, st);
        }
        c
    }

    // ---- the network and the clock -------------------------------------------------------------------------------

    fn blocked(&self, a: NodeId, b: NodeId) -> bool {
        self.down.contains(&a) || self.down.contains(&b) || self.side.get(&a).unwrap_or(&0) != self.side.get(&b).unwrap_or(&0)
    }

    fn enqueue(&mut self, env: Envelope) {
        self.stats.messages += 1;
        if matches!(env.msg, Msg::Snap { .. }) {
            self.stats.snapshot_messages += 1;
        }
        if self.blocked(env.from, env.to) || self.rng.pct(self.drop_pct) {
            self.stats.dropped += 1;
            return;
        }
        let due = self.now + 1 + self.rng.range(0, 3);
        self.seq += 1;
        self.net.insert((due, self.seq), env);
    }

    /// Move a store's outgoing messages onto the network and act on what its groups report (splits, removals).
    fn collect(&mut self, id: NodeId) {
        let opts = self.opts;
        let mut sends = Vec::new();
        let Some(st) = self.stores.get_mut(&id) else { return };
        let mut new_groups = Vec::new();
        let mut gone = Vec::new();
        for (rid, n) in st.groups.iter_mut() {
            for (to, msg) in n.out.drain(..) {
                sends.push(Envelope { from: id, to, range: *rid, msg });
            }
            for ev in n.events.drain(..) {
                match ev {
                    Event::Split { right, start, end, data, config } => new_groups.push((right, start, end, data, config)),
                    Event::Removed => gone.push(*rid),
                }
            }
        }
        for (right, start, end, data, config) in new_groups {
            match st.groups.get_mut(&right) {
                // Replaying the split after a restart: the right-hand range is already here and may have moved on.
                Some(n) if n.snap.index >= INIT_INDEX => {}
                // A blank replica was made by an early message from the right-hand leader; give it the split's state.
                Some(n) if n.last_index() == 0 => *n = Node::from_split(id, right, config, start, end, data, opts),
                Some(_) => {}
                None => {
                    st.groups.insert(right, Node::from_split(id, right, config, start, end, data, opts));
                }
            }
        }
        for rid in gone {
            if st.groups.get(&rid).is_some_and(|n| !n.config().contains(id)) {
                // A late message from the old leader may make a blank group again; it holds nothing and never campaigns,
                // and if the store is added back later the leader fills it with a snapshot.
                st.groups.remove(&rid);
            }
        }
        for e in sends {
            self.enqueue(e);
        }
    }

    fn deliver(&mut self, env: Envelope) {
        if self.blocked(env.from, env.to) {
            self.stats.dropped += 1;
            return;
        }
        let opts = self.opts;
        let Some(st) = self.stores.get_mut(&env.to) else { return };
        let n = st.groups.entry(env.range).or_insert_with(|| Node::blank(env.to, env.range, opts));
        n.handle(env.from, env.msg);
        self.collect(env.to);
    }

    /// One tick of simulated time: deliver what is due, tick every live replica, check every invariant.
    pub fn step(&mut self) {
        self.now += 1;
        let due: Vec<(u64, u64)> = self.net.range(..=(self.now, u64::MAX)).map(|(k, _)| *k).collect();
        for k in due {
            if let Some(env) = self.net.remove(&k) {
                self.deliver(env);
                self.check();
            }
        }
        let ids: Vec<NodeId> = self.stores.keys().copied().collect();
        for id in ids {
            if self.down.contains(&id) {
                continue;
            }
            for n in self.stores.get_mut(&id).unwrap().groups.values_mut() {
                n.tick();
            }
            self.collect(id);
        }
        self.check();
        if self.now.is_multiple_of(20) {
            self.check_log_matching();
        }
    }

    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step();
        }
    }

    /// Step until `done` holds or `max` ticks pass. Returns whether it held.
    pub fn run_until(&mut self, max: u64, done: impl Fn(&Cluster) -> bool) -> bool {
        for _ in 0..max {
            if done(self) {
                return true;
            }
            self.step();
        }
        done(self)
    }

    // ---- faults --------------------------------------------------------------------------------------------------

    /// Crash a store: it loses volatile state, keeps what it wrote to disk, and hears nothing until restarted.
    pub fn crash(&mut self, id: NodeId) {
        self.down.insert(id);
        for n in self.stores.get_mut(&id).unwrap().groups.values_mut() {
            n.restart();
        }
    }
    pub fn restart(&mut self, id: NodeId) {
        self.down.remove(&id);
    }
    /// Split the stores into groups that cannot talk to each other. Stores not listed stay together in group 0.
    pub fn partition(&mut self, groups: &[&[NodeId]]) {
        self.side.clear();
        for (i, g) in groups.iter().enumerate() {
            for &id in *g {
                self.side.insert(id, i as u8 + 1);
            }
        }
    }
    pub fn heal(&mut self) {
        self.side.clear();
    }
    /// Make `id` start an election for `range` right now (a leadership transfer).
    pub fn campaign(&mut self, id: NodeId, range: RangeId) {
        if let Some(n) = self.stores.get_mut(&id).and_then(|s| s.groups.get_mut(&range)) {
            n.campaign(true);
        }
        self.collect(id);
    }

    // ---- looking around ------------------------------------------------------------------------------------------

    pub fn node(&self, id: NodeId, range: RangeId) -> Option<&Node> {
        self.stores.get(&id)?.groups.get(&range)
    }
    pub fn node_mut(&mut self, id: NodeId, range: RangeId) -> Option<&mut Node> {
        self.stores.get_mut(&id)?.groups.get_mut(&range)
    }
    pub fn ranges(&self) -> BTreeSet<RangeId> {
        self.stores.values().flat_map(|s| s.groups.keys().copied()).collect()
    }
    /// The live leader of a range with the highest term (a partitioned old leader may still think it leads).
    pub fn leader_of(&self, range: RangeId) -> Option<NodeId> {
        self.stores
            .values()
            .filter(|s| !self.down.contains(&s.id))
            .filter_map(|s| s.groups.get(&range).map(|n| (s.id, n)))
            .filter(|(_, n)| n.role == Role::Leader)
            .max_by_key(|(_, n)| n.term)
            .map(|(id, _)| id)
    }
    /// Which range holds `key`, and who leads it. This is the client's lookup, standing in for the meta table.
    pub fn locate(&self, key: u64) -> Option<(RangeId, NodeId)> {
        for r in self.ranges() {
            if let Some(l) = self.leader_of(r)
                && self.node(l, r).unwrap().sm.owns(key) {
                    return Some((r, l));
                }
        }
        None
    }
    /// The ranges' bounds as the leaders see them, in key order.
    pub fn layout(&self) -> Vec<(RangeId, u64, u64)> {
        let mut v: Vec<_> = self
            .ranges()
            .into_iter()
            .filter_map(|r| self.leader_of(r).map(|l| (r, self.node(l, r).unwrap().sm.start, self.node(l, r).unwrap().sm.end)))
            .collect();
        v.sort_by_key(|x| x.1);
        v
    }
    /// Every range has a leader that has committed something in its own term.
    pub fn all_led(&self) -> bool {
        self.ranges().iter().all(|r| self.leader_of(*r).is_some_and(|l| {
            let n = self.node(l, *r).unwrap();
            n.term_at(n.commit) == Some(n.term)
        }))
    }
    pub fn get(&self, key: u64) -> Option<u64> {
        let (r, l) = self.locate(key)?;
        self.node(l, r)?.sm.data.get(&key).copied()
    }

    // ---- the client ----------------------------------------------------------------------------------------------

    pub fn fresh_value(&mut self) -> u64 {
        self.next_val += 1;
        self.next_val
    }

    /// Write through the usual path: look up the range, ask its leader, wait for the answer.
    pub fn put(&mut self, key: u64, val: u64) -> PutResult {
        let Some((range, leader)) = self.locate(key) else { return PutResult::NoLeader };
        self.put_to(range, leader, key, val)
    }

    /// Write to a named replica of a named range, skipping the lookup. A stale client does exactly this.
    pub fn put_to(&mut self, range: RangeId, leader: NodeId, key: u64, val: u64) -> PutResult {
        let r = match self.node_mut(leader, range).map(|n| n.propose(Payload::Put { key, val })) {
            Some(Ok(x)) => x,
            _ => return PutResult::NoLeader,
        };
        self.collect(leader);
        let (idx, term) = r;
        let mut res = PutResult::TimedOut;
        for _ in 0..300 {
            self.step();
            let n = self.node(leader, range);
            match n.and_then(|n| n.outcomes.get(&idx).copied()) {
                Some((t, ok)) if t == term => {
                    res = if ok { PutResult::Acked } else { PutResult::WrongRange };
                    break;
                }
                Some(_) => break,
                None => {}
            }
        }
        match res {
            PutResult::Acked => {
                self.ledger.acked.insert(key, val);
                self.ledger.maybe.remove(&key);
            }
            PutResult::TimedOut => {
                self.ledger.maybe.entry(key).or_default().insert(val);
            }
            _ => {}
        }
        res
    }

    /// Propose a split of `range` at `at` and wait until the leader has applied it.
    pub fn split(&mut self, range: RangeId, at: u64) -> Option<RangeId> {
        let leader = self.leader_of(range)?;
        let right = self.next_range;
        let (idx, term) = self.node_mut(leader, range)?.propose(Payload::Split { at, right }).ok()?;
        self.next_range += 1;
        self.collect(leader);
        for _ in 0..300 {
            self.step();
            if let Some((t, ok)) = self.node(leader, range)?.outcomes.get(&idx).copied() {
                return if t == term && ok { Some(right) } else { None };
            }
        }
        None
    }

    /// Change a range's voters to `new`: add the newcomers as learners, wait for them to catch up, then change the
    /// configuration and wait until the plain new configuration is committed.
    pub fn change_config(&mut self, range: RangeId, new: &[NodeId]) -> bool {
        let Some(leader) = self.leader_of(range) else { return false };
        let cur = self.node(leader, range).unwrap().config();
        let newcomers: Vec<NodeId> = new.iter().copied().filter(|n| !cur.contains(*n)).collect();
        for &n in &newcomers {
            self.node_mut(leader, range).unwrap().add_learner(n);
        }
        let caught_up = |c: &Cluster| {
            c.node(leader, range).is_some_and(|l| {
                l.role == Role::Leader && newcomers.iter().all(|n| l.matched.get(n).copied().unwrap_or(0) + 3 >= l.last_index())
            })
        };
        if !self.run_until(400, caught_up) {
            return false;
        }
        match self.node_mut(leader, range).map(|n| n.propose_config(new)) {
            Some(Ok(_)) => {}
            _ => return false,
        }
        self.collect(leader);
        let target: BTreeSet<NodeId> = new.iter().copied().collect();
        self.run_until(600, |c| {
            c.leader_of(range).and_then(|l| c.node(l, range)).is_some_and(|l| {
                let cfg = l.config();
                !cfg.is_joint() && cfg.voters == target && l.config_committed()
            })
        })
    }

    /// Append a configuration entry directly, without any of the guards (a test uses this to build an exact schedule).
    pub fn raw_config(&mut self, id: NodeId, range: RangeId, new: &[NodeId]) {
        if let Some(n) = self.node_mut(id, range) {
            let _ = n.propose_config(new);
        }
        self.collect(id);
    }

    /// After the faults stop: every acknowledged write must be readable, and a write that timed out may be there or not.
    pub fn verify_ledger(&self) -> Result<(), String> {
        let keys: BTreeSet<u64> = self.ledger.acked.keys().chain(self.ledger.maybe.keys()).copied().collect();
        for k in keys {
            let got = self.get(k);
            let mut ok: BTreeSet<Option<u64>> = BTreeSet::new();
            ok.insert(self.ledger.acked.get(&k).copied());
            for v in self.ledger.maybe.get(&k).into_iter().flatten() {
                ok.insert(Some(*v));
            }
            if !ok.contains(&got) {
                return Err(format!("key {k}: found {got:?}, allowed {ok:?} (acked {:?})", self.ledger.acked.get(&k)));
            }
        }
        Ok(())
    }

    // ---- the invariants ------------------------------------------------------------------------------------------

    fn check(&mut self) {
        let mut found: Vec<String> = Vec::new();
        for (sid, st) in &self.stores {
            for (rid, n) in &st.groups {
                // Election safety: at most one leader in a term, per range.
                if n.role == Role::Leader {
                    match self.leaders_seen.get(&(*rid, n.term)) {
                        Some(o) if o != sid => found.push(format!(
                            "ELECTION SAFETY: range {rid} has two leaders in term {}: store {o} and store {sid}",
                            n.term
                        )),
                        Some(_) => {}
                        None => {
                            self.leaders_seen.insert((*rid, n.term), *sid);
                            // Leader completeness: a new leader holds every entry committed so far.
                            for (&(r, i), (t, p)) in self.committed.range((*rid, 0)..=(*rid, u64::MAX)) {
                                let _ = r;
                                if i <= n.snap.index {
                                    continue;
                                }
                                match n.entry(i) {
                                    Some(e) if e.term == *t && e.payload == *p => {}
                                    _ => found.push(format!(
                                        "LEADER COMPLETENESS: store {sid} won range {rid} term {} without committed entry {i}",
                                        n.term
                                    )),
                                }
                            }
                        }
                    }
                }
                // State machine safety: every node sees the same entry at every committed index.
                let from = self.checked.entry((*sid, *rid)).or_insert(n.snap.index);
                let mut i = (*from).max(n.snap.index) + 1;
                while i <= n.commit {
                    if let Some(e) = n.entry(i) {
                        match self.committed.get(&(*rid, i)) {
                            Some((t, p)) if *t != e.term || *p != e.payload => found.push(format!(
                                "STATE MACHINE SAFETY: range {rid} index {i}: store {sid} committed {:?}@{}, another committed {:?}@{t}",
                                e.payload, e.term, p
                            )),
                            Some(_) => {}
                            None => {
                                self.committed.insert((*rid, i), (e.term, e.payload.clone()));
                            }
                        }
                    }
                    i += 1;
                }
                *from = (*from).max(n.commit);
                // Replicas that applied the same prefix hold the same state.
                if n.applied > 0 && !n.is_blank() {
                    let h = n.sm.fingerprint();
                    match self.states.get(&(*rid, n.applied)) {
                        Some(o) if *o != h => found.push(format!(
                            "REPLICA DIVERGENCE: range {rid} at applied index {}: store {sid} holds different data",
                            n.applied
                        )),
                        Some(_) => {}
                        None => {
                            self.states.insert((*rid, n.applied), h);
                        }
                    }
                }
            }
        }
        for f in found {
            if !self.violations.contains(&f) {
                self.violations.push(f);
            }
        }
    }

    /// Log matching: if two logs hold an entry with the same index and term, they agree on it and on everything before.
    pub fn check_log_matching(&mut self) {
        let mut found = Vec::new();
        for r in self.ranges() {
            let nodes: Vec<&Node> = self.stores.values().filter_map(|s| s.groups.get(&r)).collect();
            for a in 0..nodes.len() {
                for b in a + 1..nodes.len() {
                    let (x, y) = (nodes[a], nodes[b]);
                    let lo = x.snap.index.max(y.snap.index) + 1;
                    let hi = x.last_index().min(y.last_index());
                    let mut seen_equal = false;
                    for i in (lo..=hi).rev() {
                        let (ex, ey) = (x.entry(i).unwrap(), y.entry(i).unwrap());
                        let equal = ex.term == ey.term;
                        if (equal && ex.payload != ey.payload) || (!equal && seen_equal) {
                            found.push(format!("LOG MATCHING: range {r} index {i} differs between stores {} and {}", x.id, y.id));
                        }
                        seen_equal |= equal;
                    }
                }
            }
        }
        for f in found {
            if !self.violations.contains(&f) {
                self.violations.push(f);
            }
        }
    }
}
