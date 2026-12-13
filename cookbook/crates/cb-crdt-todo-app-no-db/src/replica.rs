//! A replica: local operations stamped with a dot and an HLC, delta-state sync through a causal buffer, garbage
//! collection once deletes are causally stable, and snapshot save and load.

use std::collections::{BTreeMap, BTreeSet};

use crate::codec::{R, W, fnv};
use crate::doc::{Body, Doc, Op, hlc_of};
use crate::ids::{Id, Rep, Res, Rng, Vv, vget, vle, vmax};
use crate::registers::{Hlc, Policy};
use crate::seq::Seq;

#[derive(Clone, Debug)]
pub(crate) struct Msg<N> {
    from: Rep,
    pub(crate) to: Rep,
    pub(crate) ops: Vec<Op<N>>,
    vv: Vv,
}
pub(crate) struct Replica<L: Seq> {
    pub(crate) id: Rep,
    pub(crate) doc: Doc<L>,
    pub(crate) vv: Vv,
    hlc: Hlc,
    max_seen: Hlc,
    pub(crate) policy: Policy,
    pub(crate) log: BTreeMap<Rep, BTreeMap<u64, Op<L::Node>>>,
    pub(crate) pending: Vec<Op<L::Node>>,
    rows: BTreeMap<Rep, Vv>, // last version vector each peer reported
    w: Vv, // causal-stability watermark: everything <= w is delivered at every replica
    peers: Vec<Rep>,
    pub(crate) rng: Rng,
    pub(crate) now: u64,
    skew: u64,
    gc_removed: usize,
}
impl<L: Seq> Replica<L> {
    pub(crate) fn new(id: Rep, peers: Vec<Rep>, policy: Policy, seed: u64) -> Self {
        Replica {
            id,
            doc: Doc::default(),
            vv: Vv::new(),
            hlc: Hlc {
                rep: id,
                ..Hlc::default()
            },
            max_seen: Hlc::default(),
            policy,
            log: BTreeMap::new(),
            pending: vec![],
            rows: BTreeMap::new(),
            w: Vv::new(),
            peers,
            rng: Rng::new(seed ^ ((id as u64) << 32)),
            now: 1_000,
            skew: (id as u64 * 37) % 90, // each replica's wall clock is a little off
            gc_removed: 0,
        }
    }
    fn next_dot(&self) -> Id {
        (self.id, vget(&self.vv, self.id) + 1)
    }
    fn stamp(&mut self) -> Hlc {
        self.hlc.tick(self.now + self.skew);
        assert!(
            self.hlc > self.max_seen,
            "HLC must exceed every stamp this replica has seen (causality)"
        );
        self.max_seen = self.hlc;
        self.hlc
    }
    fn commit(&mut self, body: Body<L::Node>) -> Id {
        let op = Op {
            dot: self.next_dot(),
            deps: self.vv.clone(),
            body,
        };
        self.doc.apply(&op);
        self.vv.insert(self.id, op.dot.1);
        let dot = op.dot;
        self.log.entry(self.id).or_default().insert(dot.1, op);
        dot
    }
    // ---- local operations
    pub(crate) fn add(&mut self, idx: usize, title: &str) -> Id {
        let item = self.next_dot();
        let node = self.doc.list.local_insert(item, idx, &mut self.rng);
        let hlc = self.stamp();
        self.commit(Body::Create {
            node,
            title: title.into(),
            hlc,
        })
    }
    pub(crate) fn set_title(&mut self, item: Id, val: &str) {
        let hlc = self.stamp();
        self.commit(Body::Title {
            item,
            val: val.into(),
            hlc,
        });
    }
    fn set_due(&mut self, item: Id, val: Option<u64>) {
        let hlc = self.stamp();
        self.commit(Body::Due { item, val, hlc });
    }
    pub(crate) fn set_done(&mut self, item: Id, val: bool) {
        let it = &self.doc.items[&item];
        let delta = match (val, it.is_done()) {
            (true, false) => 1,
            (false, true) => -1,
            _ => 0,
        };
        let observed = it.done_dots();
        self.commit(Body::Done {
            item,
            val,
            observed,
            delta,
        });
    }
    pub(crate) fn delete(&mut self, item: Id) {
        let observed = self.doc.items[&item].live_tags();
        self.commit(Body::Delete { item, observed });
    }
    pub(crate) fn purge_stable_dead(&mut self) -> usize {
        let vis: BTreeSet<Id> = self.doc.list.visible().into_iter().collect();
        let w = self.w.clone();
        let dead: Vec<Id> = self
            .doc
            .items
            .iter()
            .filter(|(id, it)| {
                vis.contains(id)
                    && !it.alive(self.policy)
                    && it.killed_by.is_some_and(|d| vget(&w, d.0) >= d.1)
            })
            .map(|(id, _)| *id)
            .collect();
        for item in &dead {
            self.commit(Body::Purge { item: *item });
        }
        dead.len()
    }
    pub(crate) fn typing_run(&mut self, k: usize) -> Vec<Id> {
        let at = self.rng.below(self.doc.list.visible().len() + 1);
        (0..k).map(|j| self.add(at + j, "typed")).collect()
    }
    pub(crate) fn random_op(&mut self) {
        let rows = self.doc.view(self.policy);
        let k = self.rng.below(100);
        if rows.is_empty() || k < 35 {
            let idx = self.rng.below(self.doc.list.visible().len() + 1);
            let t = format!("t{}-{}", self.id, self.next_dot().1);
            self.add(idx, &t);
            return;
        }
        let item = rows[self.rng.below(rows.len())].id;
        match k {
            35..=59 => {
                let t = format!("e{}-{}", self.id, self.next_dot().1);
                self.set_title(item, &t)
            }
            60..=71 => {
                let d = if self.rng.chance(20) {
                    None
                } else {
                    Some(self.rng.below(30) as u64)
                };
                self.set_due(item, d)
            }
            72..=91 => self.set_done(item, !rows.iter().find(|r| r.id == item).unwrap().done),
            _ => self.delete(item),
        }
    }
    // ---- replication
    pub(crate) fn make_msg(&self, to: Rep) -> Msg<L::Node> {
        let empty = Vv::new();
        let belief = self.rows.get(&to).unwrap_or(&empty);
        let ops = self
            .log
            .iter()
            .flat_map(|(o, m)| m.range(vget(belief, *o) + 1..).map(|(_, op)| op.clone()))
            .collect();
        Msg {
            from: self.id,
            to,
            ops,
            vv: self.vv.clone(),
        }
    }
    pub(crate) fn receive(&mut self, m: &Msg<L::Node>) {
        vmax(self.rows.entry(m.from).or_default(), &m.vv);
        for op in &m.ops {
            let dup = vget(&self.vv, op.dot.0) >= op.dot.1
                || self.pending.iter().any(|p| p.dot == op.dot);
            if !dup {
                self.pending.push(op.clone());
            }
        }
        self.deliver_ready();
    }
    /// The causal buffer: deliver any pending op whose origin predecessor and dependencies are all delivered.
    fn deliver_ready(&mut self) {
        while let Some(i) = self
            .pending
            .iter()
            .position(|op| op.dot.1 == vget(&self.vv, op.dot.0) + 1 && vle(&op.deps, &self.vv))
        {
            let op = self.pending.swap_remove(i);
            if let Some(h) = hlc_of(&op.body) {
                self.hlc.observe(h, self.now + self.skew);
                self.max_seen = self.max_seen.max(h);
            }
            self.doc.apply(&op);
            self.vv.insert(op.dot.0, op.dot.1);
            self.log.entry(op.dot.0).or_default().insert(op.dot.1, op);
        }
    }
    /// Update the stability watermark, then drop whatever it allows. Returns how many list tombstones were removed.
    pub(crate) fn gc(&mut self, barrier: bool) -> usize {
        let everyone: Vec<Rep> = self.peers.iter().copied().chain([self.id]).collect();
        let rows_ok = everyone
            .iter()
            .all(|r| *r == self.id || self.rows.get(r).is_some_and(|v| vle(v, &self.vv)));
        if rows_ok {
            let mut w = Vv::new();
            for origin in self.vv.keys() {
                let m = everyone
                    .iter()
                    .map(|r| {
                        vget(
                            if *r == self.id {
                                &self.vv
                            } else {
                                &self.rows[r]
                            },
                            *origin,
                        )
                    })
                    .min()
                    .unwrap();
                w.insert(*origin, m);
            }
            vmax(&mut self.w, &w);
        }
        if barrier {
            self.w = self.vv.clone(); // quiescent cut: every replica holds exactly this state, so everything delivered is stable
        }
        let wm = self.w.clone();
        let stable = move |d: Id| vget(&wm, d.0) >= d.1;
        let removed = self.doc.list.gc(&stable, barrier);
        let list = &self.doc.list;
        let policy = self.policy;
        self.doc
            .items
            .retain(|id, it| it.alive(policy) || list.contains(*id));
        for it in self.doc.items.values_mut() {
            let gone: Vec<Id> = it.tags_rm.iter().filter(|t| stable(**t)).copied().collect();
            for t in gone {
                it.tags_rm.remove(&t);
                it.tags.remove(&t);
            }
            let gone: Vec<Id> = it.done_rm.iter().filter(|t| stable(**t)).copied().collect();
            for t in gone {
                it.done_rm.remove(&t);
                it.done.remove(&t);
            }
        }
        self.gc_removed += removed;
        removed
    }
    // ---- snapshot
    pub(crate) fn save(&self) -> Vec<u8> {
        let mut w = W(b"TODO\x01".to_vec());
        w.u(self.vv.len() as u64);
        for (r, s) in &self.vv {
            w.u(*r as u64);
            w.u(*s);
        }
        w.hlc(self.hlc);
        self.doc.encode(&mut w);
        let sum = fnv(&w.0);
        w.0.extend_from_slice(&sum.to_le_bytes());
        w.0
    }
    pub(crate) fn load(
        bytes: &[u8],
        id: Rep,
        peers: Vec<Rep>,
        policy: Policy,
        seed: u64,
    ) -> Res<Self> {
        if bytes.len() < 9 || &bytes[..5] != b"TODO\x01" {
            return Err("bad magic/version".into());
        }
        let (body, sum) = bytes.split_at(bytes.len() - 4);
        if fnv(body).to_le_bytes() != sum {
            return Err("checksum mismatch".into());
        }
        let mut r = R { b: body, p: 5 };
        let mut rep = Replica::new(id, peers, policy, seed);
        for _ in 0..r.u()? {
            let (a, b) = (r.u()? as u32, r.u()?);
            rep.vv.insert(a, b);
        }
        rep.hlc = r.hlc()?;
        rep.max_seen = rep.hlc;
        rep.doc = Doc::decode(&mut r)?;
        if r.p != body.len() {
            return Err("trailing bytes".into());
        }
        Ok(rep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seq::Fugue;

    fn pair() -> (Replica<Fugue>, Replica<Fugue>) {
        (
            Replica::new(1, vec![2], Policy::AddWins, 7),
            Replica::new(2, vec![1], Policy::AddWins, 7),
        )
    }

    #[test]
    fn sync_sends_only_what_the_peer_lacks() {
        let (mut a, mut b) = pair();
        let milk = a.add(0, "milk");
        a.add(1, "eggs");
        let m = a.make_msg(2);
        assert_eq!(m.ops.len(), 2);
        b.receive(&m);
        a.receive(&b.make_msg(1)); // b reports its version vector
        assert!(a.make_msg(2).ops.is_empty(), "b already has everything");
        a.set_title(milk, "oat milk");
        assert_eq!(a.make_msg(2).ops.len(), 1);
        b.receive(&a.make_msg(2));
        assert_eq!(b.doc.view(Policy::AddWins)[0].title, "oat milk");
    }

    #[test]
    fn an_op_waits_for_its_causal_past() {
        let (mut a, mut b) = (pair().0, pair().1);
        let x = a.add(0, "x");
        let first = a.make_msg(2);
        a.set_done(x, true);
        let mut second = a.make_msg(2);
        second.ops.retain(|o| o.dot.1 == 2); // only the "done" op
        b.receive(&second);
        assert_eq!(b.pending.len(), 1);
        assert!(b.doc.view(Policy::AddWins).is_empty());
        b.receive(&first);
        assert!(b.pending.is_empty());
        assert!(b.doc.view(Policy::AddWins)[0].done);
    }

    #[test]
    fn a_snapshot_round_trips_and_rejects_bad_bytes() {
        let (mut a, _) = pair();
        let x = a.add(0, "x");
        a.set_due(x, Some(12));
        let bytes = a.save();
        let back = Replica::<Fugue>::load(&bytes, 1, vec![2], Policy::AddWins, 7).unwrap();
        assert!(back.doc == a.doc && back.vv == a.vv);
        assert!(Replica::<Fugue>::load(b"JUNK\x01....", 1, vec![2], Policy::AddWins, 7).is_err());
        let mut extra = bytes[..bytes.len() - 4].to_vec();
        extra.push(0);
        let sum = fnv(&extra);
        extra.extend_from_slice(&sum.to_le_bytes());
        assert_eq!(
            Replica::<Fugue>::load(&extra, 1, vec![2], Policy::AddWins, 7)
                .err()
                .as_deref(),
            Some("trailing bytes")
        );
    }
}
