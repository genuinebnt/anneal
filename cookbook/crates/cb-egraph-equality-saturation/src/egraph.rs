//! The e-graph: e-nodes whose children are e-classes, hash-consing (`memo`), union-find over class ids, the
//! constant-folding analysis, and egg's DEFERRED rebuild, which restores congruence once per iteration
//! instead of after every merge.

use std::collections::{BTreeMap, HashMap};

use crate::lang::{Op, Term, apply};

/// An e-class id: an index into the union-find.
pub type Id = usize;

#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub(crate) struct ENode {
    pub(crate) op: Op,
    pub(crate) kids: Vec<Id>,
}

pub(crate) struct Class {
    pub(crate) nodes: Vec<ENode>,
    /// (parent e-node as it was when recorded, the class that contains it). Used by `repair` to find stale hash-cons entries.
    parents: Vec<(ENode, Id)>,
    /// The constant-folding analysis value.
    data: Option<i64>,
}

/// The e-graph. Build one with `EGraph::default()`, add terms with `add_term`, `merge` classes you know are equal,
/// then `rebuild` to restore congruence. `run` saturates it with rules; `extract` reads the cheapest term back.
#[derive(Default)]
pub struct EGraph {
    pub(crate) uf: Vec<Id>,
    pub(crate) classes: BTreeMap<Id, Class>, // ordered so that the whole run is deterministic
    memo: HashMap<ENode, Id>,
    pending: Vec<Id>,
    analysis_pending: Vec<Id>,
    pub(crate) unions: usize,
}

impl EGraph {
    pub fn find(&self, mut i: Id) -> Id {
        while self.uf[i] != i {
            i = self.uf[i];
        }
        i
    }

    fn canon(&self, n: &ENode) -> ENode {
        ENode {
            op: n.op,
            kids: n.kids.iter().map(|&k| self.find(k)).collect(),
        }
    }

    pub(crate) fn node_data(&self, n: &ENode) -> Option<i64> {
        match n.op {
            Op::Num(c) => Some(c),
            Op::Var(_) => None,
            op => {
                let mut args = vec![];
                for &k in &n.kids {
                    args.push(self.classes[&self.find(k)].data?);
                }
                Some(apply(op, &args))
            }
        }
    }

    pub(crate) fn add(&mut self, n: ENode) -> Id {
        let n = self.canon(&n);
        if let Some(&id) = self.memo.get(&n) {
            return self.find(id);
        }
        let id = self.uf.len();
        self.uf.push(id);
        let data = self.node_data(&n);
        for &k in &n.kids {
            self.classes
                .get_mut(&k)
                .unwrap()
                .parents
                .push((n.clone(), id));
        }
        self.classes.insert(
            id,
            Class {
                nodes: vec![n.clone()],
                parents: vec![],
                data,
            },
        );
        self.memo.insert(n, id);
        if data.is_some() {
            self.modify(id);
        }
        id
    }

    /// Analysis hook: a class with a known constant must contain the literal node (so extraction can pick it).
    fn modify(&mut self, id: Id) {
        if let Some(c) = self.classes[&self.find(id)].data {
            let lit = self.add(ENode {
                op: Op::Num(c),
                kids: vec![],
            });
            self.merge(id, lit);
        }
    }

    pub fn add_term(&mut self, t: &Term) -> Id {
        let kids = t.kids.iter().map(|k| self.add_term(k)).collect();
        self.add(ENode { op: t.op, kids })
    }

    pub(crate) fn weight(&self, i: Id) -> usize {
        self.classes[&i].nodes.len() + self.classes[&i].parents.len()
    }

    pub fn merge(&mut self, a: Id, b: Id) -> Id {
        let (mut a, mut b) = (self.find(a), self.find(b));
        if a == b {
            return a;
        }
        if self.weight(a) < self.weight(b) {
            std::mem::swap(&mut a, &mut b); // union by size keeps find() paths short
        }
        self.unions += 1;
        self.uf[b] = a;
        let cb = self.classes.remove(&b).unwrap();
        let ca = self.classes.get_mut(&a).unwrap();
        let data_changed = match (ca.data, cb.data) {
            (Some(x), Some(y)) => {
                assert_eq!(
                    x, y,
                    "unsound merge: class constants {x} and {y} were unified"
                );
                false
            }
            (None, Some(y)) => {
                ca.data = Some(y);
                true
            }
            (Some(_), None) => true, // b's parents may now be foldable
            (None, None) => false,
        };
        ca.nodes.extend(cb.nodes);
        ca.parents.extend(cb.parents);
        self.pending.push(a);
        if data_changed {
            self.analysis_pending.push(a);
        }
        a
    }

    /// Restore the hash-cons/congruence invariant. Deferred: rules merge freely, then this runs once per iteration.
    pub fn rebuild(&mut self) {
        loop {
            if let Some(id) = self.pending.pop() {
                let id = self.find(id);
                self.repair(id);
            } else if let Some(id) = self.analysis_pending.pop() {
                self.propagate(self.find(id));
            } else {
                break;
            }
        }
        self.canonicalize_nodes();
    }

    pub(crate) fn repair(&mut self, id: Id) {
        let old = std::mem::take(&mut self.classes.get_mut(&id).unwrap().parents);
        for (pn, _) in &old {
            self.memo.remove(pn);
        }
        for (pn, pc) in &old {
            let pn = self.canon(pn);
            let pc = self.find(*pc);
            if let Some(existing) = self.memo.insert(pn, pc) {
                self.merge(existing, pc); // two nodes became identical: congruence
            }
        }
        let mut fresh: BTreeMap<ENode, Id> = BTreeMap::new();
        for (pn, pc) in old {
            let pn = self.canon(&pn);
            let pc = self.find(pc);
            if let Some(prev) = fresh.insert(pn, pc) {
                self.merge(prev, pc);
            }
        }
        let root = self.find(id);
        let list: Vec<(ENode, Id)> = fresh.into_iter().collect();
        self.classes.get_mut(&root).unwrap().parents.extend(list);
    }

    fn propagate(&mut self, id: Id) {
        let parents = self.classes[&id].parents.clone();
        for (pn, pc) in parents {
            let pc = self.find(pc);
            let Some(c) = self.node_data(&self.canon(&pn)) else {
                continue;
            };
            match self.classes[&pc].data {
                None => {
                    self.classes.get_mut(&pc).unwrap().data = Some(c);
                    self.analysis_pending.push(pc);
                    self.modify(pc);
                }
                Some(old) => assert_eq!(old, c, "analysis disagreement"),
            }
        }
    }

    fn canonicalize_nodes(&mut self) {
        let ids: Vec<Id> = self.classes.keys().copied().collect();
        for id in ids {
            let nodes = std::mem::take(&mut self.classes.get_mut(&id).unwrap().nodes);
            let mut v: Vec<ENode> = nodes.iter().map(|n| self.canon(n)).collect();
            v.sort();
            v.dedup();
            self.classes.get_mut(&id).unwrap().nodes = v;
        }
    }

    pub fn num_nodes(&self) -> usize {
        self.classes.values().map(|c| c.nodes.len()).sum()
    }

    /// Hash-cons invariant: every canonical node of every class is in `memo` and points at that very class.
    pub(crate) fn check_invariants(&self) {
        for (&id, c) in &self.classes {
            assert_eq!(self.find(id), id);
            for n in &c.nodes {
                assert_eq!(self.canon(n), *n, "node not canonical after rebuild");
                let got = self.memo.get(n).map(|&m| self.find(m));
                assert_eq!(got, Some(id), "memo disagrees about {n:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parse_term;

    #[test]
    fn hash_consing_never_adds_a_node_twice() {
        let mut eg = EGraph::default();
        let a = eg.add_term(&parse_term("(+ x (* x y))"));
        let nodes = eg.num_nodes();
        let b = eg.add_term(&parse_term("(+ x (* x y))"));
        assert_eq!(a, b);
        assert_eq!(eg.num_nodes(), nodes);
    }

    #[test]
    fn rebuild_restores_congruence() {
        let mut eg = EGraph::default();
        let fx = eg.add_term(&parse_term("(+ x 7)"));
        let fy = eg.add_term(&parse_term("(+ y 7)"));
        let (x, y) = (eg.add_term(&parse_term("x")), eg.add_term(&parse_term("y")));
        eg.merge(x, y);
        assert_ne!(eg.find(fx), eg.find(fy), "repair is deferred until rebuild");
        eg.rebuild();
        assert_eq!(eg.find(fx), eg.find(fy), "x = y, so x + 7 = y + 7");
        eg.check_invariants();
    }

    #[test]
    fn constant_folding_is_an_analysis() {
        let mut eg = EGraph::default();
        let sum = eg.add_term(&parse_term("(+ 1 (* 2 3))"));
        eg.rebuild();
        let seven = eg.add_term(&parse_term("7"));
        assert_eq!(
            eg.find(sum),
            eg.find(seven),
            "no rule ran: the class learned its value"
        );
    }
}
