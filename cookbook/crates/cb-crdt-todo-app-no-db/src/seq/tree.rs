//! RGA and Fugue on one tree type: each node names its parent. RGA has only right children, newest first; Fugue has
//! two sides and sorts siblings by id. Fugue tombstones are only collected at a barrier.

use std::collections::{BTreeMap, BTreeSet};

use crate::codec::{R, W};
use crate::ids::{Id, ROOT, Res, Rng};
use crate::seq::Seq;

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct TNode {
    parent: Id,
    side: u8, // 0 = left child, 1 = right child
    ts: u64,  // Lamport stamp (only RGA sorts by it)
    del: Option<Id>,
}
/// Shared tree storage: `RGA = true` means only right children, newest first; `false` is Fugue (two sides, siblings by id).
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Tree<const RGA: bool> {
    nodes: BTreeMap<Id, TNode>,
    kids: BTreeMap<(Id, u8), BTreeSet<(u64, Id)>>,
    max_ts: u64,
}
pub(crate) type Rga = Tree<true>;
pub(crate) type Fugue = Tree<false>;

enum Fr {
    Kids(Id, u8),
    Node(Id),
    Emit(Id),
}
impl<const RGA: bool> Tree<RGA> {
    fn key(n: &TNode, id: Id) -> (u64, Id) {
        (if RGA { n.ts } else { 0 }, id)
    }
    fn has_kids(&self, id: Id, side: u8) -> bool {
        self.kids.contains_key(&(id, side))
    }
    /// In-order traversal including tombstones: left kids, node, right kids.
    fn full_order(&self) -> Vec<Id> {
        let (mut out, mut st) = (
            Vec::with_capacity(self.nodes.len()),
            vec![Fr::Kids(ROOT, 1)],
        );
        while let Some(f) = st.pop() {
            match f {
                Fr::Emit(id) => out.push(id),
                Fr::Node(id) => {
                    st.extend([Fr::Kids(id, 1), Fr::Emit(id), Fr::Kids(id, 0)]);
                }
                Fr::Kids(p, s) => {
                    if let Some(set) = self.kids.get(&(p, s)) {
                        // stack pops last-pushed first, so push in reverse of the wanted visiting order
                        if RGA {
                            st.extend(set.iter().map(|k| Fr::Node(k.1)));
                        } else {
                            st.extend(set.iter().rev().map(|k| Fr::Node(k.1)));
                        }
                    }
                }
            }
        }
        out
    }
    fn unlink(&mut self, id: Id) {
        if let Some(n) = self.nodes.remove(&id) {
            let key = (n.parent, n.side);
            if let Some(set) = self.kids.get_mut(&key) {
                set.remove(&Self::key(&n, id));
                if set.is_empty() {
                    self.kids.remove(&key);
                }
            }
        }
    }
}
impl<const RGA: bool> Seq for Tree<RGA> {
    type Node = (Id, TNode);
    const NAME: &'static str = if RGA { "RGA" } else { "Fugue" };
    fn local_insert(&mut self, id: Id, idx: usize, _rng: &mut Rng) -> Self::Node {
        let vis = self.visible();
        assert!(idx <= vis.len());
        let left = if idx == 0 { ROOT } else { vis[idx - 1] };
        let (parent, side) = if RGA || !self.has_kids(left, 1) {
            (left, 1)
        } else {
            // Fugue: left has a right subtree, so go LEFT of the next node in the full traversal (it has no left kids).
            let full = self.full_order();
            let next = if left == ROOT {
                full[0]
            } else {
                full[full.iter().position(|x| *x == left).unwrap() + 1]
            };
            (next, 0)
        };
        let n = TNode {
            parent,
            side,
            ts: self.max_ts + 1,
            del: None,
        };
        self.integrate(&(id, n.clone()));
        (id, n)
    }
    fn integrate(&mut self, (id, n): &Self::Node) {
        if self.nodes.contains_key(id) {
            return;
        }
        self.kids
            .entry((n.parent, n.side))
            .or_default()
            .insert(Self::key(n, *id));
        self.max_ts = self.max_ts.max(n.ts);
        self.nodes.insert(*id, n.clone());
    }
    fn tombstone(&mut self, id: Id, dot: Id) -> bool {
        match self.nodes.get_mut(&id) {
            Some(n) => {
                n.del = Some(n.del.map_or(dot, |d| d.min(dot)));
                true
            }
            None => false,
        }
    }
    fn visible(&self) -> Vec<Id> {
        self.full_order()
            .into_iter()
            .filter(|i| self.nodes[i].del.is_none())
            .collect()
    }
    fn contains(&self, id: Id) -> bool {
        self.nodes.contains_key(&id)
    }
    fn merge(&mut self, o: &Self) {
        for (id, n) in &o.nodes {
            self.integrate(&(*id, n.clone()));
            if let Some(d) = n.del {
                self.tombstone(*id, d);
            }
        }
    }
    fn gc(&mut self, stable: &dyn Fn(Id) -> bool, barrier: bool) -> usize {
        if !RGA && !barrier {
            return 0; // Fugue may still be referenced as rightOrigin: see module docs
        }
        let mut removed = 0;
        loop {
            let dead: Vec<Id> = self
                .nodes
                .iter()
                .filter(|(id, n)| {
                    n.del.is_some_and(stable) && !self.has_kids(**id, 0) && !self.has_kids(**id, 1)
                })
                .map(|(id, _)| *id)
                .collect();
            if dead.is_empty() {
                return removed;
            }
            removed += dead.len();
            dead.into_iter().for_each(|d| self.unlink(d));
        }
    }
    fn total(&self) -> usize {
        self.nodes.len()
    }
    fn encode(&self, w: &mut W) {
        w.u(self.nodes.len() as u64);
        for (id, n) in &self.nodes {
            w.id(*id);
            w.id(n.parent);
            w.u(n.side as u64);
            w.u(n.ts);
            w.opt(n.del);
        }
    }
    fn decode(r: &mut R) -> Res<Self> {
        let mut t = Self::default();
        for _ in 0..r.u()? {
            let id = r.id()?;
            let n = TNode {
                parent: r.id()?,
                side: r.u()? as u8,
                ts: r.u()?,
                del: r.opt()?,
            };
            t.integrate(&(id, n));
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed<const RGA: bool>(
        t: &mut Tree<RGA>,
        rep: u32,
        idx: impl Fn(usize) -> usize,
        n: usize,
    ) -> Vec<(Id, TNode)> {
        let mut rng = Rng::new(1);
        (0..n)
            .map(|k| t.local_insert((rep, k as u64 + 1), idx(k), &mut rng))
            .collect()
    }

    #[test]
    fn rga_interleaves_backward_typing_and_fugue_does_not() {
        fn run<const RGA: bool>() -> Vec<u32> {
            let (mut a, mut b) = (Tree::<RGA>::default(), Tree::<RGA>::default());
            let na = typed(&mut a, 1, |_| 0, 3); // each char typed at the front
            let nb = typed(&mut b, 2, |_| 0, 3);
            nb.iter().for_each(|n| a.integrate(n));
            na.iter().for_each(|n| b.integrate(n));
            assert_eq!(a.visible(), b.visible());
            a.visible().iter().map(|id| id.0).collect()
        }
        let rga = run::<true>();
        assert!(
            rga.windows(2).any(|w| w[0] != w[1])
                && rga != [1, 1, 1, 2, 2, 2]
                && rga != [2, 2, 2, 1, 1, 1],
            "{rga:?}"
        );
        let fugue = run::<false>();
        assert!(
            fugue == [1, 1, 1, 2, 2, 2] || fugue == [2, 2, 2, 1, 1, 1],
            "{fugue:?}"
        );
    }

    #[test]
    fn gc_drops_stable_leaf_tombstones_and_fugue_waits_for_a_barrier() {
        let mut r = Rga::default();
        let nodes = typed(&mut r, 1, |k| k, 3);
        for (id, _) in &nodes {
            r.tombstone(*id, (9, 1));
        }
        assert_eq!(r.gc(&|_| false, false), 0, "nothing is stable yet");
        assert_eq!(r.gc(&|_| true, false), 3, "a chain is removed leaf first");
        let mut f = Fugue::default();
        let (id, _) = typed(&mut f, 1, |k| k, 1)[0];
        f.tombstone(id, (9, 1));
        assert_eq!(
            f.gc(&|_| true, false),
            0,
            "a Fugue tombstone may still be a right origin"
        );
        assert_eq!(f.gc(&|_| true, true), 1);
    }

    #[test]
    fn the_encoding_round_trips() {
        let mut f = Fugue::default();
        let nodes = typed(&mut f, 1, |k| k / 2, 5);
        f.tombstone(nodes[2].0, (3, 3));
        let mut w = W(vec![]);
        f.encode(&mut w);
        let back = Fugue::decode(&mut R { b: &w.0, p: 0 }).unwrap();
        assert_eq!(back, f);
    }
}
