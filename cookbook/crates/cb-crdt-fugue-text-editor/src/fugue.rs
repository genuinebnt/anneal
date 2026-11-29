//! Fugue on the treap. A node names a parent and a side. A remote insert finds its slot from the sibling set; a local
//! insert uses a shortcut and asserts that the two agree. `check_structure` compares the treap with the Fugue tree.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::engine::{Anchor, END, Engine, Id, Op, ROOT, Stick};
use crate::treap::Treap;

#[derive(Default)]
pub(crate) struct FugueDoc {
    pub(crate) tp: Treap,
    h: HashMap<Id, u32>,
    kids: BTreeMap<(Id, u8), BTreeSet<Id>>,
    /// How many times the whole document was walked. Editing paths must not move it (`local_edits_do_not_scan`).
    pub(crate) full_scans: std::cell::Cell<u64>,
}
impl FugueDoc {
    fn handle(&self, id: Id) -> u32 {
        self.h[&id]
    }
    fn last(&self, mut x: Id) -> Id {
        while let Some(k) = self.kids.get(&(x, 1)).and_then(|s| s.iter().next_back()) {
            x = *k;
        }
        x
    }
    fn first(&self, mut x: Id) -> Id {
        while let Some(k) = self.kids.get(&(x, 0)).and_then(|s| s.iter().next()) {
            x = *k;
        }
        x
    }
    /// Total index where a node (parent, side, id) must be spliced in: siblings are ordered by id and each owns a contiguous subtree.
    fn slot(&self, parent: Id, side: u8, id: Id) -> usize {
        let prev = self
            .kids
            .get(&(parent, side))
            .and_then(|s| s.range(..id).next_back().copied());
        if let Some(p) = prev {
            return self.tp.rank_total(self.handle(self.last(p))) + 1;
        }
        if side == 1 {
            return if parent == ROOT {
                0
            } else {
                self.tp.rank_total(self.handle(parent)) + 1
            };
        }
        match self.kids.get(&(parent, 0)).and_then(|s| s.iter().next()) {
            Some(min) => self.tp.rank_total(self.handle(self.first(*min))),
            None => self.tp.rank_total(self.handle(parent)),
        }
    }
    fn has_right_kid(&self, id: Id) -> bool {
        self.kids.contains_key(&(id, 1))
    }
}
impl Engine for FugueDoc {
    const NAME: &'static str = "Fugue";
    fn has(&self, id: Id) -> bool {
        self.h.contains_key(&id)
    }
    fn apply(&mut self, op: &Op) -> bool {
        match op {
            Op::Del { target } => match self.h.get(target) {
                Some(&i) => {
                    self.tp.set_deleted(i);
                    true
                }
                None => false,
            },
            Op::Ins {
                id, a, side, ch, ..
            } => {
                if self.h.contains_key(id) {
                    return true;
                }
                if *a != ROOT && !self.h.contains_key(a) {
                    return false;
                }
                let pos = self.slot(*a, *side, *id);
                let i = self.tp.insert_at(pos, *id, *ch);
                self.h.insert(*id, i);
                self.kids.entry((*a, *side)).or_default().insert(*id);
                true
            }
        }
    }
    fn local_insert(&mut self, id: Id, idx: usize, ch: char) -> Op {
        let left = if idx == 0 {
            ROOT
        } else {
            self.tp.n[self.tp.by_visible(idx - 1).unwrap() as usize].id
        };
        let (parent, side, fast_pos) = if !self.has_right_kid(left) {
            (
                left,
                1,
                if left == ROOT {
                    0
                } else {
                    self.tp.rank_total(self.handle(left)) + 1
                },
            )
        } else {
            // rightOrigin = next node in the FULL order (tombstones count); it has no left kids, so we go to its left.
            let pos = if left == ROOT {
                0
            } else {
                self.tp.rank_total(self.handle(left)) + 1
            };
            let right = self.tp.n[self.tp.by_total(pos).unwrap() as usize].id;
            (right, 0, self.tp.rank_total(self.handle(right)))
        };
        let op = Op::Ins {
            id,
            a: parent,
            b: END,
            side,
            ch,
        };
        assert_eq!(
            self.slot(parent, side, id),
            fast_pos,
            "local shortcut and general slot rule must agree"
        );
        assert!(self.apply(&op));
        op
    }
    fn local_delete_id(&mut self, id: Id) -> Option<Op> {
        let i = *self.h.get(&id)?;
        if self.tp.n[i as usize].del {
            return None;
        }
        self.tp.set_deleted(i);
        Some(Op::Del { target: id })
    }
    fn visible_ids(&self) -> Vec<Id> {
        self.full_scans.set(self.full_scans.get() + 1);
        self.tp
            .in_order()
            .into_iter()
            .filter(|i| !self.tp.n[*i as usize].del)
            .map(|i| self.tp.n[i as usize].id)
            .collect()
    }
    fn text(&self) -> String {
        self.full_scans.set(self.full_scans.get() + 1);
        self.tp
            .in_order()
            .into_iter()
            .filter(|i| !self.tp.n[*i as usize].del)
            .map(|i| self.tp.n[i as usize].ch)
            .collect()
    }
    fn len(&self) -> usize {
        self.tp.len_visible()
    }
    fn chars_at(&self, idx: usize, n: usize) -> Vec<(Id, char)> {
        (idx..idx + n)
            .map(|k| &self.tp.n[self.tp.by_visible(k).expect("range inside the document") as usize])
            .map(|x| (x.id, x.ch))
            .collect()
    }
    fn anchor_at(&self, idx: usize, stick: Stick) -> Anchor {
        let k = match stick {
            Stick::Left => idx.checked_sub(1),
            Stick::Right => Some(idx),
        };
        Anchor {
            id: k
                .and_then(|k| self.tp.by_visible(k))
                .map(|h| self.tp.n[h as usize].id),
            stick,
        }
    }
    /// The treap is only an index: its order must equal the Fugue definition (left subtrees, node, right subtrees, siblings by id).
    fn check_structure(&self) {
        enum Fr {
            Kids(Id, u8),
            Node(Id),
            Emit(Id),
        }
        let (mut want, mut st) = (vec![], vec![Fr::Kids(ROOT, 1)]);
        while let Some(f) = st.pop() {
            match f {
                Fr::Emit(id) => want.push(id),
                Fr::Node(id) => st.extend([Fr::Kids(id, 1), Fr::Emit(id), Fr::Kids(id, 0)]),
                Fr::Kids(p, side) => st.extend(
                    self.kids
                        .get(&(p, side))
                        .into_iter()
                        .flatten()
                        .rev()
                        .map(|k| Fr::Node(*k)),
                ),
            }
        }
        let got: Vec<Id> = self
            .tp
            .in_order()
            .iter()
            .map(|h| self.tp.n[*h as usize].id)
            .collect();
        assert_eq!(
            got, want,
            "treap order differs from the Fugue tree traversal"
        );
        assert_eq!(self.tp.len_total(), want.len());
        assert_eq!(
            self.tp.len_visible(),
            self.tp.n.iter().filter(|x| !x.del).count(),
            "visible counts are stale"
        );
    }
    fn index_of(&self, a: &Anchor) -> usize {
        match (a.id, a.stick) {
            (None, Stick::Left) => 0,
            (None, Stick::Right) => self.len(),
            (Some(id), s) => {
                let i = self.handle(id);
                let before = self.tp.rank_visible(i);
                if s == Stick::Left {
                    before + (!self.tp.n[i as usize].del) as usize
                } else {
                    before
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(doc: &mut FugueDoc, rep: u32, at: usize, s: &str) -> Vec<Op> {
        s.chars()
            .enumerate()
            .map(|(k, ch)| doc.local_insert((rep, k as u64 + 1), at + k, ch))
            .collect()
    }

    #[test]
    fn two_authors_typing_at_one_spot_keep_their_words_whole() {
        let (mut a, mut b) = (FugueDoc::default(), FugueDoc::default());
        let oa = typed(&mut a, 1, 0, "abc");
        let ob = typed(&mut b, 2, 0, "xyz");
        ob.iter().for_each(|o| assert!(a.apply(o)));
        oa.iter().rev().for_each(|o| {
            b.apply(o);
        });
        oa.iter().for_each(|o| assert!(b.apply(o)));
        assert_eq!(a.text(), b.text());
        assert!(
            ["abcxyz", "xyzabc"].contains(&a.text().as_str()),
            "{}",
            a.text()
        );
        a.check_structure();
        b.check_structure();
    }

    #[test]
    fn an_insert_whose_parent_is_missing_is_refused_until_it_arrives() {
        let mut a = FugueDoc::default();
        let ops = typed(&mut a, 1, 0, "hi");
        let mut b = FugueDoc::default();
        assert!(
            !b.apply(&ops[1]),
            "'i' hangs off 'h', which b does not have"
        );
        assert!(b.apply(&ops[0]) && b.apply(&ops[1]) && b.apply(&ops[1]));
        assert_eq!(b.text(), "hi");
    }

    #[test]
    fn a_cursor_follows_its_character_through_remote_edits() {
        let mut a = FugueDoc::default();
        typed(&mut a, 1, 0, "abcd");
        let cur = a.anchor_at(2, Stick::Left); // after 'b'
        a.local_insert((2, 1), 0, '>');
        let b = a.visible_ids()[2];
        a.local_delete_id(b);
        assert_eq!(a.text(), ">acd");
        assert_eq!(a.index_of(&cur), 2, "the deleted 'b' still marks the spot");
    }
}
