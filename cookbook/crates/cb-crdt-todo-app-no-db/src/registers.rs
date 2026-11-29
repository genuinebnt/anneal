//! The small CRDTs one todo item is made of: the hybrid logical clock, an LWW register, the add-wins or remove-wins
//! policy, and `Item`, whose fields each merge on their own.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{Id, Rep};

/// Hybrid logical clock: wall time when it moves forward, a logical counter when it does not, replica id breaks ties.
/// Causally later events always get a bigger stamp even if a replica's wall clock is behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Hlc {
    pub(crate) wall: u64,
    pub(crate) logical: u32,
    pub(crate) rep: Rep,
}
impl Hlc {
    pub(crate) fn tick(&mut self, pt: u64) {
        if pt > self.wall {
            self.wall = pt;
            self.logical = 0;
        } else {
            self.logical += 1;
        }
    }
    pub(crate) fn observe(&mut self, m: Hlc, pt: u64) {
        let w = self.wall.max(m.wall).max(pt);
        self.logical = if w == self.wall && w == m.wall {
            self.logical.max(m.logical) + 1
        } else if w == self.wall {
            self.logical + 1
        } else if w == m.wall {
            m.logical + 1
        } else {
            0
        };
        self.wall = w;
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Lww<T> {
    pub(crate) hlc: Hlc,
    pub(crate) val: T,
}
impl<T: Clone> Lww<T> {
    pub(crate) fn set(&mut self, hlc: Hlc, val: &T) {
        if hlc > self.hlc {
            self.hlc = hlc;
            self.val = val.clone();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Policy {
    AddWins,
    RemoveWins,
}

/// One todo item: every field is its own small CRDT, so concurrent edits to different fields all survive.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Item {
    pub(crate) title: Lww<String>,
    pub(crate) due: Lww<Option<u64>>,
    pub(crate) done: BTreeMap<Id, bool>, // multi-value register: dot -> value
    pub(crate) done_rm: BTreeSet<Id>,    // dots overwritten by a later write that observed them
    pub(crate) tags: BTreeSet<Id>,       // OR-set add tags (creation and every edit is an "add")
    pub(crate) tags_rm: BTreeSet<Id>,    // observed-removed tags
    pub(crate) killed_by: Option<Id>, // smallest delete dot (remove-wins flag + GC stability anchor)
}
impl Item {
    pub(crate) fn live_tags(&self) -> Vec<Id> {
        self.tags.difference(&self.tags_rm).copied().collect()
    }
    pub(crate) fn alive(&self, p: Policy) -> bool {
        !self.live_tags().is_empty() && (p == Policy::AddWins || self.killed_by.is_none())
    }
    pub(crate) fn done_dots(&self) -> Vec<Id> {
        self.done
            .keys()
            .filter(|d| !self.done_rm.contains(d))
            .copied()
            .collect()
    }
    pub(crate) fn is_done(&self) -> bool {
        self.done
            .iter()
            .any(|(d, v)| *v && !self.done_rm.contains(d))
    }
    pub(crate) fn merge(&mut self, o: &Item) {
        self.title.set(o.title.hlc, &o.title.val);
        self.due.set(o.due.hlc, &o.due.val);
        self.done.extend(o.done.iter().map(|(k, v)| (*k, *v)));
        self.done_rm.extend(&o.done_rm);
        self.tags.extend(&o.tags);
        self.tags_rm.extend(&o.tags_rm);
        self.killed_by = match (self.killed_by, o.killed_by) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hlc_counts_when_the_wall_clock_stands_still() {
        let mut h = Hlc {
            rep: 1,
            ..Hlc::default()
        };
        h.tick(50);
        let a = h;
        h.tick(40); // the wall clock went backwards
        assert!(h > a && h.wall == 50 && h.logical == 1);
        h.observe(
            Hlc {
                wall: 80,
                logical: 4,
                rep: 2,
            },
            60,
        );
        assert_eq!(
            (h.wall, h.logical),
            (80, 5),
            "a stamp from the future pulls the clock forward"
        );
    }

    #[test]
    fn an_edit_concurrent_with_a_delete_wins_only_under_add_wins() {
        let mut it = Item::default();
        it.tags.insert((1, 1));
        // the delete observed tag (1, 1); a concurrent edit added (2, 1)
        it.tags_rm.insert((1, 1));
        it.killed_by = Some((3, 1));
        it.tags.insert((2, 1));
        assert!(it.alive(Policy::AddWins));
        assert!(!it.alive(Policy::RemoveWins));
    }

    #[test]
    fn merging_items_is_commutative_and_keeps_both_done_values() {
        let mut a = Item::default();
        a.title.set(
            Hlc {
                wall: 2,
                logical: 0,
                rep: 1,
            },
            &"a".to_string(),
        );
        a.done.insert((1, 1), true);
        let mut b = Item::default();
        b.title.set(
            Hlc {
                wall: 3,
                logical: 0,
                rep: 2,
            },
            &"b".to_string(),
        );
        b.done.insert((2, 1), false);
        let (mut ab, mut ba) = (a.clone(), b.clone());
        ab.merge(&b);
        ba.merge(&a);
        assert_eq!(ab, ba);
        assert_eq!(ab.title.val, "b", "the newer HLC wins");
        assert_eq!(ab.done_dots().len(), 2);
        assert!(ab.is_done(), "the read policy is: done wins");
    }
}
