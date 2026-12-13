//! An Elle-style isolation checker for list-append histories (Kingsbury and Alvaro, "Elle: Inferring Isolation Anomalies from
//! Experimental Observations", VLDB 2020). It never looks at the database: from what clients saw it infers each key's version
//! order and builds the dependency graph of Adya's thesis, then names the cycles.
//!
//! INFERENCE. Every read returns a whole list, and appends add to the end, so the longest list read for a key IS the order its
//! versions were installed in (each shorter read must be a prefix, or the history is impossible: `IncompatibleOrder`). Each
//! appended value is unique, so each list element names the transaction that wrote it. From that:
//!
//! * `ww`: the writer of one element precedes the writer of the next element of the same list.
//! * `wr`: a reader that saw a list ending in `e` read the version `e`'s writer installed.
//! * `rw` (antidependency): that reader did NOT see the next element, so it precedes the next element's writer.
//!
//! ANOMALIES, from the weakest isolation level that forbids them:
//! * G0 (write cycle): a cycle of `ww` edges only. Forbidden by READ UNCOMMITTED and up.
//! * G1a (aborted read): a committed transaction read a value an aborted one wrote. G1b (intermediate read): it read a value that
//!   was not the writer's last append to that key. G1c: a cycle of `ww` and `wr` edges. All forbidden by READ COMMITTED.
//! * G-single (read skew): a cycle with exactly ONE `rw` edge. Forbidden by snapshot isolation.
//! * G2 (anti-dependency cycle): a cycle with at least one `rw` edge. Write skew is the classic one (two `rw` edges). Forbidden
//!   only by SERIALIZABLE. Anything `check` accepts has an acyclic graph, which is conflict serializability.
//!
//! The checker is sound for what it reports (a cycle in inferred edges is a real violation) and complete for the histories
//! this crate generates, because a final read of every key makes every committed append observed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::history::{Key, Op, TxId, TxnRecord, Val};

#[derive(Clone, Debug, PartialEq)]
pub enum Anomaly {
    Internal(TxId),
    IncompatibleOrder(Key),
    G1a { reader: TxId, writer: TxId },
    G1b { reader: TxId, writer: TxId },
    G0(Vec<TxId>),
    G1c(Vec<TxId>),
    GSingle(Vec<TxId>),
    G2(Vec<TxId>),
}

impl Anomaly {
    pub fn name(&self) -> &'static str {
        match self {
            Anomaly::Internal(_) => "internal",
            Anomaly::IncompatibleOrder(_) => "incompatible-order",
            Anomaly::G1a { .. } => "G1a",
            Anomaly::G1b { .. } => "G1b",
            Anomaly::G0(_) => "G0",
            Anomaly::G1c(_) => "G1c",
            Anomaly::GSingle(_) => "G-single",
            Anomaly::G2(_) => "G2",
        }
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub anomalies: Vec<Anomaly>,
    pub ww: usize,
    pub wr: usize,
    pub rw: usize,
}

impl Report {
    pub fn valid(&self) -> bool {
        self.anomalies.is_empty()
    }
    pub fn has(&self, name: &str) -> bool {
        self.anomalies.iter().any(|a| a.name() == name)
    }
    pub fn names(&self) -> BTreeSet<&'static str> {
        self.anomalies.iter().map(|a| a.name()).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Ww,
    Wr,
    Rw,
}

type Graph = BTreeMap<TxId, Vec<(TxId, Kind)>>;

/// Shortest path `from -> to` (`from != to`) using only edges of the allowed kinds, both ends included.
fn path(g: &Graph, from: TxId, to: TxId, allowed: &[Kind]) -> Option<Vec<TxId>> {
    let mut prev: BTreeMap<TxId, TxId> = BTreeMap::new();
    let mut q = VecDeque::from([from]);
    let mut seen = BTreeSet::from([from]);
    while let Some(u) = q.pop_front() {
        if u == to {
            let mut p = vec![u];
            while let Some(&x) = prev.get(p.last().unwrap()) {
                p.push(x);
            }
            p.reverse();
            return Some(p);
        }
        for &(v, k) in g.get(&u).into_iter().flatten() {
            if allowed.contains(&k) && seen.insert(v) {
                prev.insert(v, u);
                q.push_back(v);
            }
        }
    }
    None
}

pub fn check(history: &[TxnRecord]) -> Report {
    let mut rep = Report::default();
    let ok: BTreeMap<TxId, &TxnRecord> = history.iter().filter(|t| t.ok).map(|t| (t.id, t)).collect();

    // Who wrote each (key, value), and is it that transaction's last append to the key?
    let mut writer: BTreeMap<(Key, Val), (TxId, bool, bool)> = BTreeMap::new(); // (txn, committed, last-for-key)
    for t in history {
        let mut last: BTreeMap<Key, Val> = BTreeMap::new();
        for op in &t.ops {
            if let Op::Append(k, v) = op {
                writer.insert((*k, *v), (t.id, t.ok, false));
                last.insert(*k, *v);
            }
        }
        for (k, v) in last {
            writer.get_mut(&(k, v)).unwrap().2 = true;
        }
    }

    // A read that follows the transaction's own appends ends with them; that tail says nothing about version order, so cut it
    // off. A read that does not end with them is an internal inconsistency (the database lost the transaction's own write).
    let mut reads: Vec<(TxId, Key, Vec<Val>)> = Vec::new();
    for t in ok.values() {
        let mut own: BTreeMap<Key, Vec<Val>> = BTreeMap::new();
        for op in &t.ops {
            match op {
                Op::Append(k, v) => own.entry(*k).or_default().push(*v),
                Op::Read(k, l) => {
                    let mine = own.get(k).map(|m| m.as_slice()).unwrap_or(&[]);
                    if !l.ends_with(mine) {
                        rep.anomalies.push(Anomaly::Internal(t.id));
                        reads.push((t.id, *k, l.clone()));
                    } else {
                        reads.push((t.id, *k, l[..l.len() - mine.len()].to_vec()));
                    }
                }
            }
        }
    }

    // Version order per key: the longest list anyone read; every other read must be a prefix of it.
    let mut order: BTreeMap<Key, Vec<Val>> = BTreeMap::new();
    for (_, k, l) in &reads {
        if l.len() > order.get(k).map_or(0, |o| o.len()) {
            order.insert(*k, l.clone());
        }
    }
    let mut bad_keys = BTreeSet::new();
    for (_, k, l) in &reads {
        let o = order.get(k).map(|o| o.as_slice()).unwrap_or(&[]);
        if !o.starts_with(l) && bad_keys.insert(*k) {
            rep.anomalies.push(Anomaly::IncompatibleOrder(*k));
        }
    }

    // G1a (read a value an aborted transaction wrote) and G1b (read a writer's intermediate value).
    for (r, k, l) in &reads {
        for v in l {
            if let Some(&(w, false, _)) = writer.get(&(*k, *v)) {
                rep.anomalies.push(Anomaly::G1a { reader: *r, writer: w });
            }
        }
        if let Some(&(w, true, false)) = l.last().and_then(|v| writer.get(&(*k, *v)))
            && w != *r
        {
            rep.anomalies.push(Anomaly::G1b { reader: *r, writer: w });
        }
    }

    // The dependency graph.
    let mut g: Graph = BTreeMap::new();
    let add = |g: &mut Graph, rep: &mut Report, u: TxId, v: TxId, k: Kind| {
        if u != v && ok.contains_key(&u) && ok.contains_key(&v) {
            let e = g.entry(u).or_default();
            if !e.contains(&(v, k)) {
                e.push((v, k));
                match k {
                    Kind::Ww => rep.ww += 1,
                    Kind::Wr => rep.wr += 1,
                    Kind::Rw => rep.rw += 1,
                }
            }
        }
    };
    for (k, o) in &order {
        for pair in o.windows(2) {
            if let (Some(a), Some(b)) = (writer.get(&(*k, pair[0])), writer.get(&(*k, pair[1]))) {
                add(&mut g, &mut rep, a.0, b.0, Kind::Ww);
            }
        }
    }
    for (r, k, l) in &reads {
        let o = order.get(k).map(|o| o.as_slice()).unwrap_or(&[]);
        if !o.starts_with(l) {
            continue;
        }
        if let Some(w) = l.last().and_then(|v| writer.get(&(*k, *v))) {
            add(&mut g, &mut rep, w.0, *r, Kind::Wr);
        }
        if let Some(w) = o.get(l.len()).and_then(|v| writer.get(&(*k, *v))) {
            add(&mut g, &mut rep, *r, w.0, Kind::Rw);
        }
    }

    // Cycles, strictest class first. A transaction's own read of its own append gives no edge (u == v is skipped).
    let edges: Vec<(TxId, TxId, Kind)> = g.iter().flat_map(|(&u, vs)| vs.iter().map(move |&(v, k)| (u, v, k))).collect();
    let find = |want: &dyn Fn(Kind) -> bool, back: &[Kind]| -> Option<Vec<TxId>> {
        edges.iter().filter(|e| want(e.2)).find_map(|&(u, v, _)| path(&g, v, u, back).map(|p| [vec![u], p].concat()))
    };
    if let Some(c) = find(&|k| k == Kind::Ww, &[Kind::Ww]) {
        rep.anomalies.push(Anomaly::G0(c));
    }
    if let Some(c) = find(&|k| k == Kind::Wr, &[Kind::Ww, Kind::Wr]) {
        rep.anomalies.push(Anomaly::G1c(c));
    }
    if let Some(c) = find(&|k| k == Kind::Rw, &[Kind::Ww, Kind::Wr]) {
        rep.anomalies.push(Anomaly::GSingle(c));
    }
    if !rep.has("G-single")
        && let Some(c) = find(&|k| k == Kind::Rw, &[Kind::Ww, Kind::Wr, Kind::Rw])
    {
        rep.anomalies.push(Anomaly::G2(c));
    }
    rep
}
