//! One chain of replicas, simulated message by message.
//!
//! Nodes never share memory: everything goes through per-link FIFO queues (`links`), and `step` delivers the front message of a randomly
//! chosen non-empty link. FIFO within a link is what TCP gives; the random choice between links is the network's timing. A "master" (the
//! coordination service of the paper, assumed reliable and not implemented) changes the chain with `fail` and `join`.
use crate::Rng;
use crate::check::{Kind, Op};
use std::collections::{BTreeMap, HashMap, VecDeque};

pub type Key = u64;
pub type NodeId = usize;
const CLIENT: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// reads go to the tail only (van Renesse and Schneider)
    Classic,
    /// reads go to any node; a node holding an uncommitted version asks the tail which version is committed (Terrace and Freedman)
    Craq,
    /// reads go to any node and return its newest version, committed or not. Not linearizable; kept to show what the version query is for.
    DirtyLocal,
}

#[derive(Clone, Debug)]
struct Ver {
    ver: u64,
    val: u64,
    /// the client write this version came from, completed when it commits
    op: usize,
}

/// All versions of one key on one node, oldest first, and the newest one known to be committed (0 = none).
#[derive(Clone, Default, Debug)]
struct KeyState {
    vers: Vec<Ver>,
    clean: u64,
}

impl KeyState {
    fn latest(&self) -> u64 {
        self.vers.last().map_or(0, |v| v.ver)
    }
}

#[derive(Clone, Debug)]
enum Msg {
    ClientWrite { op: usize, key: Key, val: u64 },
    ClientRead { op: usize, key: Key },
    Write { op: usize, key: Key, ver: u64, val: u64 },
    Ack { key: Key, ver: u64 },
    VerQuery { op: usize, key: Key, from: NodeId },
    VerReply { op: usize, key: Key, ver: u64 },
}

struct Node {
    alive: bool,
    store: HashMap<Key, KeyState>,
}

#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub reads_served: Vec<u64>,
    pub version_queries: u64,
    pub messages: u64,
}

pub struct Cluster {
    pub mode: Mode,
    nodes: Vec<Node>,
    /// the chain, head first
    pub chain: Vec<NodeId>,
    links: BTreeMap<(usize, usize), VecDeque<Msg>>,
    /// reads waiting for the tail's answer: operation -> (node, key)
    waiting: HashMap<usize, (NodeId, Key)>,
    pub history: Vec<Op>,
    pub tick: u64,
    rng: Rng,
    pub stats: Stats,
}

impl Cluster {
    pub fn new(nodes: usize, mode: Mode, seed: u64) -> Cluster {
        assert!(nodes >= 1);
        Cluster {
            mode,
            nodes: (0..nodes).map(|_| Node { alive: true, store: HashMap::new() }).collect(),
            chain: (0..nodes).collect(),
            links: BTreeMap::new(),
            waiting: HashMap::new(),
            history: Vec::new(),
            tick: 0,
            rng: Rng(seed),
            stats: Stats { reads_served: vec![0; nodes], ..Stats::default() },
        }
    }

    pub fn head(&self) -> NodeId {
        self.chain[0]
    }
    pub fn tail(&self) -> NodeId {
        *self.chain.last().unwrap()
    }
    fn pos(&self, n: NodeId) -> usize {
        self.chain.iter().position(|&x| x == n).expect("node is not in the chain")
    }
    fn succ(&self, n: NodeId) -> Option<NodeId> {
        self.chain.get(self.pos(n) + 1).copied()
    }
    fn pred(&self, n: NodeId) -> Option<NodeId> {
        let p = self.pos(n);
        (p > 0).then(|| self.chain[p - 1])
    }

    // ---- client side -------------------------------------------------------------------------------------------------------------

    /// Invoke a write; it completes when the tail commits it. Returns the operation id.
    pub fn write(&mut self, key: Key, val: u64) -> usize {
        self.tick += 1;
        let op = self.history.len();
        self.history.push(Op { key, kind: Kind::Write(val), inv: self.tick, resp: None, result: None });
        let h = self.head();
        self.send(CLIENT, h, Msg::ClientWrite { op, key, val });
        op
    }

    /// Invoke a read at the node in position `at_pos` of the chain (taken modulo its length). In `Classic` mode the read goes to the tail
    /// whatever `at_pos` says.
    pub fn read(&mut self, key: Key, at_pos: usize) -> usize {
        self.tick += 1;
        let op = self.history.len();
        self.history.push(Op { key, kind: Kind::Read, inv: self.tick, resp: None, result: None });
        let at = if self.mode == Mode::Classic { self.tail() } else { self.chain[at_pos % self.chain.len()] };
        self.send(CLIENT, at, Msg::ClientRead { op, key });
        op
    }

    fn complete(&mut self, op: usize, result: Option<Option<u64>>) {
        if self.history[op].resp.is_none() {
            self.tick += 1;
            self.history[op].resp = Some(self.tick);
            self.history[op].result = result;
        }
    }

    // ---- network -----------------------------------------------------------------------------------------------------------------

    fn send(&mut self, from: usize, to: NodeId, m: Msg) {
        self.stats.messages += 1;
        self.links.entry((from, to)).or_default().push_back(m);
    }

    pub fn in_flight(&self) -> usize {
        self.links.values().map(|q| q.len()).sum()
    }

    /// Deliver the front message of one randomly chosen link. Returns false when nothing is in flight.
    pub fn step(&mut self) -> bool {
        let live: Vec<(usize, usize)> = self.links.iter().filter(|(_, q)| !q.is_empty()).map(|(k, _)| *k).collect();
        if live.is_empty() {
            return false;
        }
        let link = live[self.rng.below(live.len())];
        let m = self.links.get_mut(&link).unwrap().pop_front().unwrap();
        self.tick += 1;
        self.handle(link.1, m);
        true
    }

    /// Deliver the front message of one named link (`from` = `None` for the client), to replay a particular interleaving.
    pub fn deliver(&mut self, from: Option<NodeId>, to: NodeId) -> bool {
        let link = (from.unwrap_or(CLIENT), to);
        let Some(m) = self.links.get_mut(&link).and_then(|q| q.pop_front()) else {
            return false;
        };
        self.tick += 1;
        self.handle(to, m);
        true
    }

    pub fn run_until_idle(&mut self) {
        while self.step() {}
    }

    // ---- node side ---------------------------------------------------------------------------------------------------------------

    fn handle(&mut self, n: NodeId, m: Msg) {
        match m {
            Msg::ClientWrite { op, key, val } => {
                if n != self.head() {
                    let h = self.head();
                    return self.send(n, h, Msg::ClientWrite { op, key, val });
                }
                let ver = self.nodes[n].store.entry(key).or_default().latest() + 1;
                self.apply_write(n, op, key, ver, val);
            }
            Msg::Write { op, key, ver, val } => {
                let ks = self.nodes[n].store.entry(key).or_default();
                if ver <= ks.latest() {
                    // a resend after a reconfiguration. If we already know it is committed, our predecessor missed the acknowledgement.
                    if ver <= ks.clean
                        && let Some(p) = self.pred(n)
                    {
                        self.send(n, p, Msg::Ack { key, ver });
                    }
                    return;
                }
                self.apply_write(n, op, key, ver, val);
            }
            Msg::Ack { key, ver } => {
                let ks = self.nodes[n].store.entry(key).or_default();
                ks.clean = ks.clean.max(ver);
                let c = ks.clean;
                ks.vers.retain(|v| v.ver >= c);
                if let Some(p) = self.pred(n) {
                    self.send(n, p, Msg::Ack { key, ver });
                }
            }
            Msg::ClientRead { op, key } => {
                if self.mode == Mode::Classic && n != self.tail() {
                    let t = self.tail();
                    return self.send(n, t, Msg::ClientRead { op, key });
                }
                let ks = self.nodes[n].store.entry(key).or_default().clone();
                let dirty = ks.latest() > ks.clean;
                if self.mode == Mode::Craq && dirty && n != self.tail() {
                    self.stats.version_queries += 1;
                    self.waiting.insert(op, (n, key));
                    let t = self.tail();
                    self.send(n, t, Msg::VerQuery { op, key, from: n });
                } else {
                    // clean, the tail, or the broken mode that answers from its newest copy
                    let v = ks.vers.last().map(|v| v.val);
                    self.stats.reads_served[n] += 1;
                    self.complete(op, Some(v));
                }
            }
            Msg::VerQuery { op, key, from } => {
                if n != self.tail() {
                    let t = self.tail();
                    return self.send(n, t, Msg::VerQuery { op, key, from });
                }
                let ver = self.nodes[n].store.entry(key).or_default().clean;
                self.send(n, from, Msg::VerReply { op, key, ver });
            }
            Msg::VerReply { op, key, ver } => {
                if self.waiting.remove(&op).is_none() {
                    return; // a reply to a read whose node failed and was re-issued
                }
                let ks = &self.nodes[n].store[&key];
                // the committed version is still here unless a newer commit already cleaned it; then the newer clean one is as good
                let v = ks.vers.iter().find(|v| v.ver == ver).or_else(|| ks.vers.iter().find(|v| v.ver == ks.clean)).map(|v| v.val);
                self.stats.reads_served[n] += 1;
                self.complete(op, Some(v));
            }
        }
    }

    /// Store a new version at `n` and pass it on, or commit it if `n` is the tail.
    fn apply_write(&mut self, n: NodeId, op: usize, key: Key, ver: u64, val: u64) {
        self.nodes[n].store.entry(key).or_default().vers.push(Ver { ver, val, op });
        match self.succ(n) {
            Some(s) => self.send(n, s, Msg::Write { op, key, ver, val }),
            None => self.commit_all_dirty(n),
        }
    }

    /// The tail commits everything it holds: completes the writes, drops old versions, and starts the acknowledgement back.
    fn commit_all_dirty(&mut self, n: NodeId) {
        let mut acks = Vec::new();
        let mut done = Vec::new();
        for (&key, ks) in self.nodes[n].store.iter_mut() {
            if ks.latest() > ks.clean {
                done.extend(ks.vers.iter().filter(|v| v.ver > ks.clean).map(|v| v.op));
                ks.clean = ks.latest();
                let c = ks.clean;
                ks.vers.retain(|v| v.ver >= c);
                acks.push((key, c));
            }
        }
        for op in done {
            self.complete(op, None);
        }
        if let Some(p) = self.pred(n) {
            acks.sort();
            for (key, ver) in acks {
                self.send(n, p, Msg::Ack { key, ver });
            }
        }
    }

    // ---- the master --------------------------------------------------------------------------------------------------------------

    /// Node `f` crashes. Its queues are lost, the master removes it from the chain, and the survivors repair the gap:
    /// * a node with a new successor resends its uncommitted versions to it (it dedupes, and re-acknowledges what it already committed);
    /// * a node that becomes the tail commits what it holds, because nothing is downstream of it any more;
    /// * a new head simply starts assigning versions after the newest it has seen;
    /// * reads waiting for the old tail's answer are asked again.
    pub fn fail(&mut self, f: NodeId) {
        assert!(self.chain.len() > 1, "the last replica cannot fail without losing the data");
        let before: HashMap<NodeId, Option<NodeId>> = self.chain.iter().map(|&n| (n, self.succ(n))).collect();
        self.nodes[f].alive = false;
        self.links.retain(|&(a, b), _| a != f && b != f);
        self.waiting.retain(|_, (n, _)| *n != f);
        self.chain.retain(|&n| n != f);
        let t = self.tail();
        if before[&t].is_some() {
            self.commit_all_dirty(t);
        }
        let chain = self.chain.clone();
        for &n in &chain {
            if self.succ(n) != before[&n]
                && let Some(s) = self.succ(n)
            {
                let mut resend: Vec<(Key, Ver)> = Vec::new();
                for (&key, ks) in &self.nodes[n].store {
                    resend.extend(ks.vers.iter().filter(|v| v.ver > ks.clean).map(|v| (key, v.clone())));
                }
                resend.sort_by_key(|(k, v)| (*k, v.ver));
                for (key, v) in resend {
                    self.send(n, s, Msg::Write { op: v.op, key, ver: v.ver, val: v.val });
                }
            }
        }
        let ask: Vec<(usize, NodeId, Key)> = self.waiting.iter().map(|(&op, &(n, k))| (op, n, k)).collect();
        for (op, n, key) in ask {
            self.send(n, t, Msg::VerQuery { op, key, from: n });
        }
    }

    /// A new node joins at the tail with a copy of the old tail's committed state (modelled as instantaneous; a real transfer streams it
    /// while writes keep arriving). Returns its id.
    pub fn join(&mut self) -> NodeId {
        let old_tail = self.tail();
        let store = self.nodes[old_tail].store.clone();
        let id = self.nodes.len();
        self.nodes.push(Node { alive: true, store });
        self.stats.reads_served.push(0);
        self.chain.push(id);
        id
    }

    /// Committed value of a key as seen by the tail, for tests and demos.
    pub fn tail_value(&self, key: Key) -> Option<u64> {
        self.nodes[self.tail()].store.get(&key).and_then(|ks| ks.vers.last()).map(|v| v.val)
    }

    /// The newest value each live node holds for a key, in chain order, with whether it is committed there.
    pub fn view(&self, key: Key) -> Vec<(NodeId, Option<u64>, bool)> {
        self.chain
            .iter()
            .map(|&n| {
                let ks = self.nodes[n].store.get(&key);
                (n, ks.and_then(|k| k.vers.last()).map(|v| v.val), ks.is_none_or(|k| k.latest() == k.clean))
            })
            .collect()
    }
}
