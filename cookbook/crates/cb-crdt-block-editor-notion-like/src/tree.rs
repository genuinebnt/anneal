//! The movable tree (Kleppmann et al.). Every move has a Lamport stamp and is applied in stamp order: an older op that
//! arrives late undoes the newer ones, is applied, and they are redone. A move that would make a cycle is skipped.
//! Sibling order is a fractional key (`between`) made unique with the op's dot (`unique`).

use std::collections::BTreeMap;

use crate::model::{Id, Stamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Parent {
    Root,
    Trash,
    Block(Id),
}
pub(crate) type Key = Vec<u32>;
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MoveOp {
    pub(crate) stamp: Stamp,
    pub(crate) child: Id,
    pub(crate) parent: Parent,
    pub(crate) key: Key,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LogEntry {
    op: MoveOp,
    old: Option<(Parent, Key)>,
    pub(crate) applied: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct MoveState {
    pub(crate) tree: BTreeMap<Id, (Parent, Key)>,
    pub(crate) log: Vec<LogEntry>, // sorted by stamp
    pub(crate) redone: usize, // how many log entries were undone/redone by out-of-order arrivals (a statistic)
}
impl MoveState {
    fn is_ancestor(&self, anc: Id, mut p: Parent) -> bool {
        // walks up from `p`; bounded because the tree never contains cycles (that is the invariant)
        for _ in 0..=self.tree.len() {
            match p {
                Parent::Block(b) if b == anc => return true,
                Parent::Block(b) => match self.tree.get(&b) {
                    Some((pp, _)) => p = *pp,
                    None => return false,
                },
                _ => return false,
            }
        }
        panic!("cycle in tree")
    }
    fn do_move(&mut self, op: MoveOp) -> LogEntry {
        let old = self.tree.get(&op.child).cloned();
        let cyc = self.is_ancestor(op.child, op.parent);
        if !cyc {
            self.tree.insert(op.child, (op.parent, op.key.clone()));
        }
        LogEntry {
            op,
            old,
            applied: !cyc,
        }
    }
    fn undo(&mut self, e: &LogEntry) {
        if e.applied {
            match &e.old {
                Some(o) => self.tree.insert(e.op.child, o.clone()),
                None => self.tree.remove(&e.op.child),
            };
        }
    }
    /// Undo every newer entry, apply `op` at its place in timestamp order, redo the newer ones (they may now decide differently).
    pub(crate) fn integrate(&mut self, op: MoveOp) {
        if self.log.iter().any(|e| e.op.stamp == op.stamp) {
            return;
        }
        let at = self.log.partition_point(|e| e.op.stamp < op.stamp);
        let tail: Vec<LogEntry> = self.log.split_off(at);
        tail.iter().rev().for_each(|e| self.undo(e));
        self.redone += tail.len();
        let e = self.do_move(op);
        self.log.push(e);
        for t in tail {
            let e = self.do_move(t.op);
            self.log.push(e);
        }
    }
    pub(crate) fn children(&self, p: Parent) -> Vec<Id> {
        let mut v: Vec<(&Key, Id)> = self
            .tree
            .iter()
            .filter(|(_, (pp, _))| *pp == p)
            .map(|(c, (_, k))| (k, *c))
            .collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }
}
const BASE: u32 = 1 << 16;
/// A key strictly between `lo` and `hi` (None = unbounded), lexicographic order, shorter prefix sorts first.
/// Needs `lo < hi` and keys that never end in digit 0: nothing fits between two EQUAL keys (or between `[5]` and `[5, 0]`).
pub(crate) fn between(lo: &[u32], hi: Option<&[u32]>) -> Key {
    assert!(
        hi.is_none_or(|h| lo < h),
        "between() needs lo < hi, got {lo:?} and {hi:?}"
    );
    let (mut out, mut tight) = (vec![], hi.is_some());
    for i in 0.. {
        let l = lo.get(i).copied().unwrap_or(0);
        let h = if tight {
            hi.unwrap().get(i).copied().unwrap_or(0)
        } else {
            BASE
        };
        if h > l + 1 {
            out.push((l + h) / 2);
            return out;
        }
        out.push(l);
        tight = tight && h == l;
    }
    unreachable!()
}

/// Two replicas inserting at the same spot compute the same `between` result, so every minted key gets a suffix derived from the op's dot.
/// `between` always diverges from `hi` BEFORE its last digit, so appending digits keeps the key inside the bounds. The last digit is never 0.
pub(crate) fn unique(mut key: Key, dot: Id) -> Key {
    assert!(
        dot.0 < BASE && dot.1 < 1 << 30,
        "dot does not fit the key suffix"
    );
    key.extend([dot.0, (dot.1 >> 15) as u32, (dot.1 & 0x7fff) as u32 + 1]);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(lam: u64, rep: u32, child: Id, parent: Parent) -> MoveOp {
        MoveOp {
            stamp: (lam, rep),
            child,
            parent,
            key: unique(between(&[], None), (rep, lam)),
        }
    }

    #[test]
    fn between_finds_room_and_unique_stays_inside_the_bounds() {
        let lo = vec![5];
        let hi = vec![6];
        let k = between(&lo, Some(&hi));
        assert!(lo < k && k < hi, "{k:?}");
        let u = unique(k.clone(), (3, 77));
        assert!(lo < u && u < hi && u.last() != Some(&0), "{u:?}");
        assert!(between(&[], None) > vec![]);
    }

    #[test]
    fn the_later_of_two_cyclic_moves_is_skipped() {
        let (x, y) = ((1, 1), (1, 2));
        let mut s = MoveState::default();
        s.integrate(mv(1, 1, x, Parent::Root));
        s.integrate(mv(2, 1, y, Parent::Root));
        s.integrate(mv(3, 1, x, Parent::Block(y)));
        s.integrate(mv(4, 2, y, Parent::Block(x)));
        assert_eq!(s.tree[&x].0, Parent::Block(y));
        assert_eq!(s.tree[&y].0, Parent::Root);
        assert_eq!(s.log.iter().filter(|e| !e.applied).count(), 1);
    }

    #[test]
    fn any_arrival_order_gives_the_same_tree() {
        let (x, y, z) = ((1, 1), (1, 2), (1, 3));
        let ops = [
            mv(1, 1, x, Parent::Root),
            mv(2, 1, y, Parent::Root),
            mv(3, 1, z, Parent::Block(x)),
            mv(4, 2, x, Parent::Block(z)), // a cycle once z is under x
            mv(5, 1, y, Parent::Block(z)),
            mv(6, 2, z, Parent::Trash),
        ];
        let mut want = MoveState::default();
        ops.iter().for_each(|o| want.integrate(o.clone()));
        let mut back = MoveState::default();
        ops.iter().rev().for_each(|o| back.integrate(o.clone()));
        assert_eq!(back.tree, want.tree);
        assert_eq!(back.log, want.log);
        assert!(
            back.redone > 0,
            "older ops arriving late undo and redo newer ones"
        );
        assert_eq!(want.children(Parent::Trash), vec![z]);
    }
}
