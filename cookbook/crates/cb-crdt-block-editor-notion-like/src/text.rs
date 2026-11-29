//! The text of one block: a Fugue sequence of characters with tombstones. A new character is placed by Fugue's rule,
//! so concurrent insertions at one spot never interleave character by character.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Id, ROOT};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CNode {
    pub(crate) parent: Id,
    pub(crate) side: u8,
    pub(crate) ch: char,
    pub(crate) del: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Text {
    pub(crate) nodes: BTreeMap<Id, CNode>,
    kids: BTreeMap<(Id, u8), BTreeSet<Id>>,
}
enum Fr {
    Kids(Id, u8),
    Node(Id),
    Emit(Id),
}
impl Text {
    pub(crate) fn full_order(&self) -> Vec<Id> {
        let (mut out, mut st) = (vec![], vec![Fr::Kids(ROOT, 1)]);
        while let Some(f) = st.pop() {
            match f {
                Fr::Emit(id) => out.push(id),
                Fr::Node(id) => st.extend([Fr::Kids(id, 1), Fr::Emit(id), Fr::Kids(id, 0)]),
                Fr::Kids(p, s) => {
                    if let Some(set) = self.kids.get(&(p, s)) {
                        st.extend(set.iter().rev().map(|k| Fr::Node(*k)));
                    }
                }
            }
        }
        out
    }
    pub(crate) fn visible(&self) -> Vec<Id> {
        self.full_order()
            .into_iter()
            .filter(|i| !self.nodes[i].del)
            .collect()
    }
    pub(crate) fn string(&self) -> String {
        self.visible().iter().map(|i| self.nodes[i].ch).collect()
    }
    /// Fugue's insert rule for a new char at visible index `idx`: (parent, side).
    pub(crate) fn place(&self, idx: usize) -> (Id, u8) {
        let vis = self.visible();
        let left = if idx == 0 { ROOT } else { vis[idx - 1] };
        if !self.kids.contains_key(&(left, 1)) {
            return (left, 1);
        }
        let full = self.full_order();
        let next = if left == ROOT {
            full[0]
        } else {
            full[full.iter().position(|x| *x == left).unwrap() + 1]
        };
        (next, 0)
    }
    pub(crate) fn integrate(&mut self, id: Id, n: CNode) {
        if self.nodes.contains_key(&id) {
            return;
        }
        self.kids.entry((n.parent, n.side)).or_default().insert(id);
        self.nodes.insert(id, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types `s` at visible index `at`, as replica `rep` with dots counting up from `first`.
    fn type_at(t: &mut Text, rep: u32, first: u64, at: usize, s: &str) {
        for (k, ch) in s.chars().enumerate() {
            let (parent, side) = t.place(at + k);
            t.integrate(
                (rep, first + k as u64),
                CNode {
                    parent,
                    side,
                    ch,
                    del: false,
                },
            );
        }
    }

    #[test]
    fn typing_appends_and_inserts_where_the_cursor_is() {
        let mut t = Text::default();
        type_at(&mut t, 1, 1, 0, "hed");
        type_at(&mut t, 1, 10, 2, "llo worl");
        assert_eq!(t.string(), "hello world");
    }

    #[test]
    fn concurrent_words_at_one_spot_do_not_interleave() {
        let mut base = Text::default();
        type_at(&mut base, 1, 1, 0, "[]");
        let (mut a, mut b) = (base.clone(), base.clone());
        type_at(&mut a, 2, 1, 1, "abc");
        type_at(&mut b, 3, 1, 1, "xyz");
        // each side integrates the other's nodes, in a different order
        for (id, n) in b.nodes.clone().into_iter().rev() {
            a.integrate(id, n);
        }
        for (id, n) in a.nodes.clone() {
            b.integrate(id, n);
        }
        assert_eq!(a.string(), b.string());
        assert!(
            ["[abcxyz]", "[xyzabc]"].contains(&a.string().as_str()),
            "{}",
            a.string()
        );
    }

    #[test]
    fn a_tombstone_hides_a_char_but_keeps_its_place() {
        let mut t = Text::default();
        type_at(&mut t, 1, 1, 0, "abc");
        let b = t.visible()[1];
        t.nodes.get_mut(&b).unwrap().del = true;
        assert_eq!(t.string(), "ac");
        assert_eq!(t.full_order().len(), 3);
        type_at(&mut t, 1, 10, 1, "X");
        assert_eq!(t.string(), "aXc");
    }
}
