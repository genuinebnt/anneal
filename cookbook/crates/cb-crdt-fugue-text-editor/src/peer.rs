//! A peer: a causal buffer (an op waits until every id it names exists), per-user undo and redo with inverse ops,
//! and `set_text`, which turns any new string into minimal inserts and deletes.

use std::collections::HashMap;

use crate::diff::{Edit, diff};
use crate::engine::{Anchor, Engine, Id, Op, Rep, Stick};

#[derive(Clone, Debug)]
pub(crate) struct Act {
    insert: bool, // true: this action inserted `ids`; false: it deleted them
    ids: Vec<Id>,
    text: String,
    anchor: Anchor, // Left-sticky anchor of the character BEFORE the affected span
}
pub(crate) struct Peer<E: Engine> {
    id: Rep,
    pub(crate) eng: E,
    ctr: u64,
    pub(crate) pending: Vec<Op>,
    pub(crate) undo: Vec<Act>,
    redo: Vec<Act>,
}
impl<E: Engine> Peer<E> {
    pub(crate) fn new(id: Rep) -> Self {
        Peer {
            id,
            eng: E::default(),
            ctr: 0,
            pending: vec![],
            undo: vec![],
            redo: vec![],
        }
    }
    pub(crate) fn fresh(&mut self) -> Id {
        self.ctr += 1;
        (self.id, self.ctr)
    }
    fn insert_raw(&mut self, idx: usize, text: &str, ops: &mut Vec<Op>) -> Vec<Id> {
        let mut ids = vec![];
        for (k, ch) in text.chars().enumerate() {
            let id = self.fresh();
            ops.push(self.eng.local_insert(id, idx + k, ch));
            ids.push(id);
        }
        ids
    }
    fn delete_ids(&mut self, ids: &[Id], ops: &mut Vec<Op>) -> Vec<Id> {
        ids.iter()
            .filter_map(|id| self.eng.local_delete_id(*id).map(|op| (*id, op)))
            .map(|(id, op)| {
                ops.push(op);
                id
            })
            .collect()
    }
    fn char_of(&self, id: Id, ids: &[Id], text: &str) -> char {
        text.chars()
            .nth(ids.iter().position(|x| *x == id).unwrap())
            .unwrap()
    }
    // user actions (recorded for undo)
    pub(crate) fn type_text(&mut self, idx: usize, text: &str) -> Vec<Op> {
        let anchor = self.eng.anchor_at(idx, Stick::Left);
        let mut ops = vec![];
        let ids = self.insert_raw(idx, text, &mut ops);
        self.undo.push(Act {
            insert: true,
            ids,
            text: text.into(),
            anchor,
        });
        self.redo.clear();
        ops
    }
    pub(crate) fn delete_range(&mut self, idx: usize, len: usize) -> Vec<Op> {
        let (ids, text): (Vec<Id>, String) = self.eng.chars_at(idx, len).into_iter().unzip();
        let anchor = self.eng.anchor_at(idx, Stick::Left);
        let mut ops = vec![];
        self.delete_ids(&ids, &mut ops);
        self.undo.push(Act {
            insert: false,
            ids,
            text,
            anchor,
        });
        self.redo.clear();
        ops
    }
    /// Apply the inverse of `a` and return the action that would undo THAT (so redo works the same way).
    fn invert(&mut self, a: Act, ops: &mut Vec<Op>) -> Act {
        if a.insert {
            let gone = self.delete_ids(&a.ids, ops);
            let text = gone
                .iter()
                .map(|g| self.char_of(*g, &a.ids, &a.text))
                .collect();
            Act {
                insert: false,
                ids: gone,
                text,
                anchor: a.anchor,
            }
        } else {
            let idx = self.eng.index_of(&a.anchor); // the anchor survived remote edits: this is where the text belonged
            let ids = self.insert_raw(idx, &a.text, ops);
            // The revived characters have NEW ids: older stack entries that mention the dead ids must follow them.
            let remap: HashMap<Id, Id> = a.ids.iter().copied().zip(ids.iter().copied()).collect();
            for act in self.undo.iter_mut().chain(self.redo.iter_mut()) {
                act.ids
                    .iter_mut()
                    .for_each(|i| *i = *remap.get(i).unwrap_or(i));
                act.anchor.id = act.anchor.id.map(|i| *remap.get(&i).unwrap_or(&i));
            }
            let anchor = Anchor {
                id: a.anchor.id.map(|i| *remap.get(&i).unwrap_or(&i)),
                ..a.anchor
            };
            Act {
                insert: true,
                ids,
                text: a.text,
                anchor,
            }
        }
    }
    pub(crate) fn undo_one(&mut self) -> Vec<Op> {
        let mut ops = vec![];
        if let Some(a) = self.undo.pop() {
            let inv = self.invert(a, &mut ops);
            self.redo.push(inv);
        }
        ops
    }
    pub(crate) fn redo_one(&mut self) -> Vec<Op> {
        let mut ops = vec![];
        if let Some(a) = self.redo.pop() {
            let inv = self.invert(a, &mut ops);
            self.undo.push(inv);
        }
        ops
    }
    /// Make the document equal `new` using a minimal LCS diff.
    pub(crate) fn set_text(&mut self, new: &str) -> Vec<Op> {
        let old: Vec<char> = self.eng.text().chars().collect();
        let new: Vec<char> = new.chars().collect();
        let (mut ops, ids) = (vec![], self.eng.visible_ids());
        for e in diff(&old, &new) {
            match e {
                Edit::Del(i) => {
                    self.delete_ids(&[ids[i]], &mut ops);
                }
                Edit::Ins(at_new, ch) => {
                    // earlier edits are already applied, so the current doc is new[..at_new] + the rest of old: index == at_new
                    let id = self.fresh();
                    ops.push(self.eng.local_insert(id, at_new, ch));
                }
            }
        }
        ops
    }
    pub(crate) fn receive(&mut self, op: &Op) {
        self.pending.push(op.clone());
        loop {
            let before = self.pending.len();
            let mut rest = vec![];
            for op in std::mem::take(&mut self.pending) {
                if !self.eng.apply(&op) {
                    rest.push(op);
                }
            }
            self.pending = rest;
            if self.pending.len() == before || self.pending.is_empty() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fugue::FugueDoc;

    #[test]
    fn undo_of_a_delete_puts_the_text_back_where_it_was() {
        let (mut a, mut b) = (Peer::<FugueDoc>::new(1), Peer::<FugueDoc>::new(2));
        a.type_text(0, "hello world")
            .iter()
            .for_each(|o| b.receive(o));
        a.delete_range(5, 6).iter().for_each(|o| b.receive(o));
        b.type_text(0, ">> ").iter().for_each(|o| a.receive(o));
        a.undo_one().iter().for_each(|o| b.receive(o));
        assert_eq!(a.eng.text(), ">> hello world");
        assert_eq!(b.eng.text(), a.eng.text());
        a.redo_one();
        assert_eq!(a.eng.text(), ">> hello");
    }

    #[test]
    fn set_text_reaches_any_string() {
        let mut p = Peer::<FugueDoc>::new(1);
        p.type_text(0, "kitten");
        p.set_text("sitting");
        assert_eq!(p.eng.text(), "sitting");
        p.set_text("");
        assert_eq!(p.eng.text(), "");
    }

    #[test]
    fn ops_that_arrive_early_wait_in_the_buffer() {
        let mut a = Peer::<FugueDoc>::new(1);
        let ops = a.type_text(0, "abc");
        let mut b = Peer::<FugueDoc>::new(2);
        for o in ops.iter().rev() {
            b.receive(o);
        }
        assert!(b.pending.is_empty());
        assert_eq!(b.eng.text(), "abc");
    }
}
