//! A replica: causal delivery (version vector + dot per op), and the local editing API for structure: create, move,
//! delete, change kind, set an attribute, and block-level undo and redo.

use crate::doc::{Body, Doc, Op};
use crate::model::{Id, Kind, Rep, Vv, vget, vle};
use crate::tree::{Key, Parent, between, unique};

pub(crate) struct Replica {
    id: Rep,
    pub(crate) doc: Doc,
    vv: Vv,
    lam: u64,
    pub(crate) pending: Vec<Op>,
    pub(crate) log: Vec<Op>,
    pub(crate) undo: Vec<Vec<Body>>,
    pub(crate) redo: Vec<Vec<Body>>,
}
impl Replica {
    pub(crate) fn new(id: Rep) -> Replica {
        Replica {
            id,
            doc: Doc::default(),
            vv: Vv::new(),
            lam: 0,
            pending: vec![],
            log: vec![],
            undo: vec![],
            redo: vec![],
        }
    }
    fn next_dot(&self) -> Id {
        (self.id, vget(&self.vv, self.id) + 1)
    }
    pub(crate) fn emit(&mut self, body: Body) -> (Op, Id) {
        self.lam += 1;
        let op = Op {
            dot: self.next_dot(),
            deps: self.vv.clone(),
            lam: self.lam,
            body,
        };
        self.doc.apply(&op);
        self.vv.insert(self.id, op.dot.1);
        self.log.push(op.clone());
        let d = op.dot;
        (op, d)
    }
    pub(crate) fn receive(&mut self, op: &Op) {
        if vget(&self.vv, op.dot.0) < op.dot.1 && !self.pending.iter().any(|p| p.dot == op.dot) {
            self.pending.push(op.clone());
        }
        while let Some(i) = self
            .pending
            .iter()
            .position(|o| o.dot.1 == vget(&self.vv, o.dot.0) + 1 && vle(&o.deps, &self.vv))
        {
            let o = self.pending.swap_remove(i);
            self.lam = self.lam.max(o.lam);
            self.doc.apply(&o);
            self.vv.insert(o.dot.0, o.dot.1);
            self.log.push(o);
        }
    }
    // ---- structure
    /// The sibling key for the NEXT op this replica emits (it is made unique with that op's dot). Trash is unordered: its key is empty.
    fn key_for(&self, parent: Parent, index: usize, exclude: Option<Id>) -> Key {
        if parent == Parent::Trash {
            return vec![];
        }
        let sibs: Vec<Id> = self
            .doc
            .mv
            .children(parent)
            .into_iter()
            .filter(|c| Some(*c) != exclude)
            .collect();
        let index = index.min(sibs.len());
        let lo = if index == 0 {
            vec![]
        } else {
            self.doc.mv.tree[&sibs[index - 1]].1.clone()
        };
        let hi = sibs.get(index).map(|c| self.doc.mv.tree[c].1.clone());
        unique(between(&lo, hi.as_deref()), self.next_dot())
    }
    pub(crate) fn new_block(&mut self, parent: Parent, index: usize, kind: Kind) -> (Vec<Op>, Id) {
        let key = self.key_for(parent, index, None);
        let child = self.next_dot();
        let (o1, _) = self.emit(Body::Move { child, parent, key });
        let mut ops = vec![o1];
        if kind != Kind::Paragraph {
            ops.push(self.emit(Body::SetKind { block: child, kind }).0);
        }
        self.undo.push(vec![Body::Move {
            child,
            parent: Parent::Trash,
            key: vec![],
        }]);
        self.redo.clear();
        (ops, child)
    }
    pub(crate) fn move_block(&mut self, child: Id, parent: Parent, index: usize) -> Op {
        let old = self.doc.mv.tree.get(&child).cloned();
        let key = self.key_for(parent, index, Some(child));
        if let Some((p, k)) = old {
            self.undo.push(vec![Body::Move {
                child,
                parent: p,
                key: k,
            }]);
            self.redo.clear();
        }
        self.emit(Body::Move { child, parent, key }).0
    }
    pub(crate) fn delete_block(&mut self, child: Id) -> Op {
        self.move_block(child, Parent::Trash, 0)
    }
    pub(crate) fn set_kind(&mut self, block: Id, kind: Kind) -> Op {
        self.undo.push(vec![Body::SetKind {
            block,
            kind: self.doc.kind(block),
        }]);
        self.redo.clear();
        self.emit(Body::SetKind { block, kind }).0
    }
    pub(crate) fn set_attr(&mut self, block: Id, name: &str, val: &str) -> Op {
        self.emit(Body::SetAttr {
            block,
            name: name.into(),
            val: val.into(),
        })
        .0
    }
    fn invert_stack(&mut self, from_undo: bool) -> Vec<Op> {
        let Some(bodies) = (if from_undo {
            self.undo.pop()
        } else {
            self.redo.pop()
        }) else {
            return vec![];
        };
        let mut ops = vec![];
        let mut inverse = vec![];
        for b in bodies {
            // record how to undo THIS application before applying it
            match &b {
                Body::Move { child, .. } => {
                    if let Some((p, k)) = self.doc.mv.tree.get(child).cloned() {
                        inverse.push(Body::Move {
                            child: *child,
                            parent: p,
                            key: k,
                        });
                    }
                }
                Body::SetKind { block, .. } => inverse.push(Body::SetKind {
                    block: *block,
                    kind: self.doc.kind(*block),
                }),
                _ => {}
            }
            ops.push(self.emit(b).0);
        }
        if from_undo {
            self.redo.push(inverse)
        } else {
            self.undo.push(inverse)
        }
        ops
    }
    pub(crate) fn undo_block_op(&mut self) -> Vec<Op> {
        self.invert_stack(true)
    }
    pub(crate) fn redo_block_op(&mut self) -> Vec<Op> {
        self.invert_stack(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_op_waits_in_the_causal_buffer_until_what_it_depends_on_arrives() {
        let mut a = Replica::new(1);
        let (create, blk) = a.new_block(Parent::Root, 0, Kind::Paragraph);
        let rename = a.set_kind(blk, Kind::Quote);
        let mut b = Replica::new(2);
        b.receive(&rename);
        assert_eq!(
            b.pending.len(),
            1,
            "the kind change depends on the block's creation"
        );
        assert!(b.doc.mv.tree.is_empty());
        create.iter().for_each(|o| b.receive(o));
        b.receive(&rename); // a duplicate is ignored
        assert!(b.pending.is_empty());
        assert_eq!(b.doc.kind(blk), Kind::Quote);
        assert_eq!(b.log.len(), 2);
    }

    #[test]
    fn deleting_a_block_moves_it_to_the_trash_and_undo_brings_it_back() {
        let mut r = Replica::new(1);
        let (_, a) = r.new_block(Parent::Root, 0, Kind::Paragraph);
        let (_, b) = r.new_block(Parent::Root, 1, Kind::Paragraph);
        r.delete_block(a);
        assert_eq!(r.doc.mv.children(Parent::Root), vec![b]);
        assert!(!r.doc.is_live(a));
        r.undo_block_op();
        assert_eq!(r.doc.mv.children(Parent::Root), vec![a, b]);
    }
}
