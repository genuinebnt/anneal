//! The simulator's core. Events sit in a queue keyed by (tick, sequence number), so ties never depend on chance. Every
//! event is mixed into a trace hash, `buggify` widens race windows only in simulation, and the first invariant
//! violation is kept with its tick.

use std::collections::BTreeMap;

use crate::plan::{Ext, OpSpec, Plan, Rng};
use crate::state::{Client, Entry, Ev, HOp, Node};
use crate::{N, PROBE, PROBE_AT, T_END, Variant};

pub(crate) struct Sim {
    pub(crate) now: u64,
    pub(crate) handled: u64, // events handled so far: the clock of the client history
    pub(crate) rng: Rng,
    seq: u64,
    pub(crate) queue: BTreeMap<(u64, u64), Ev>,
    pub(crate) nodes: Vec<Node>,
    pub(crate) variant: Variant,
    pub(crate) group: [u8; N],
    pub(crate) reliable: bool,
    pub(crate) next_ticket: u64,
    // oracle
    pub(crate) committed: BTreeMap<usize, Entry>,
    pub(crate) leaders: BTreeMap<u64, usize>,
    pub(crate) violation: Option<String>,
    // clients
    pub(crate) specs: BTreeMap<usize, OpSpec>,
    pub(crate) clients: BTreeMap<usize, Client>,
    pub(crate) history: BTreeMap<usize, HOp>,
    // trace
    pub(crate) hash: u64,
    text: bool,
    pub(crate) trace: Vec<String>,
    pub(crate) buggify_hits: u64,
    pub(crate) buggify_on: bool,
}

impl Sim {
    pub(crate) fn new(seed: u64, variant: Variant, plan: &Plan, text: bool) -> Sim {
        let mut s = Sim {
            now: 0,
            handled: 0,
            rng: Rng::new(seed),
            seq: 0,
            queue: BTreeMap::new(),
            nodes: (0..N).map(|_| Node::new()).collect(),
            variant,
            group: [0; N],
            reliable: false,
            next_ticket: 0,
            committed: BTreeMap::new(),
            leaders: BTreeMap::new(),
            violation: None,
            specs: BTreeMap::new(),
            clients: BTreeMap::new(),
            history: BTreeMap::new(),
            hash: 0xcbf2_9ce4_8422_2325,
            text,
            trace: vec![],
            buggify_hits: 0,
            buggify_on: true,
        };
        for n in 0..N {
            s.nodes[n].election_deadline = 20 + s.rng.below(40);
            s.at(1, Ev::Tick { node: n, epoch: 0 });
        }
        for item in plan {
            if let Ext::Op(o) = &item.ext {
                s.specs.insert(o.id, o.clone());
                s.at(item.at, Ev::ClientStart { op: o.id });
            } else {
                s.at(item.at, Ev::Ext(item.ext.clone()));
            }
        }
        // after T_END the world heals: reliable network, nobody left down, and a probe write to prove liveness
        s.at(T_END, Ev::Ext(Ext::Heal));
        let probe = OpSpec {
            id: PROBE,
            key: 0,
            put: Some(PROBE as i64),
        };
        s.specs.insert(PROBE, probe);
        s.at(PROBE_AT, Ev::ClientStart { op: PROBE });
        s
    }
    fn at(&mut self, t: u64, ev: Ev) {
        self.seq += 1;
        self.queue.insert((t.max(self.now), self.seq), ev);
    }
    pub(crate) fn after(&mut self, d: u64, ev: Ev) {
        self.at(self.now + d, ev);
    }
    pub(crate) fn tr(&mut self, tag: &str, a: u64, b: u64, c: u64) {
        for x in [a, b, c, tag.len() as u64] {
            self.hash ^= x;
            self.hash = self.hash.wrapping_mul(0x100_0000_01b3);
        }
        if self.text {
            let line = format!("{:>5} {tag} {a} {b} {c}", self.now);
            self.trace.push(line);
        }
    }
    pub(crate) fn buggify(&mut self, p: u64) -> bool {
        let hit = self.buggify_on && self.rng.pm(p);
        if hit {
            self.buggify_hits += 1;
        }
        hit
    }
    pub(crate) fn violate(&mut self, what: String) {
        if self.violation.is_none() {
            self.violation = Some(format!("t={} {what}", self.now));
        }
    }
}
