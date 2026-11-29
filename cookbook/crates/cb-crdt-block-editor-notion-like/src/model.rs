//! The small types everything else uses: replica ids and dots, version vectors, Lamport stamps, block kinds, mark
//! kinds and their expand rule, the gap a mark is anchored to, and the last-writer-wins register.

use std::collections::BTreeMap;

pub(crate) type Rep = u32;
pub(crate) type Id = (Rep, u64);
pub(crate) const ROOT: Id = (u32::MAX, 0);
pub(crate) type Vv = BTreeMap<Rep, u64>;
pub(crate) type Stamp = (u64, Rep);

pub(crate) fn vget(v: &Vv, r: Rep) -> u64 {
    v.get(&r).copied().unwrap_or(0)
}
pub(crate) fn vle(a: &Vv, b: &Vv) -> bool {
    a.iter().all(|(r, s)| *s <= vget(b, *r))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Kind {
    #[default]
    Paragraph,
    Heading(u8),
    Bullet,
    Numbered,
    Todo,
    Quote,
    Code,
    Divider,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MarkKind {
    Link,
    Bold,
    Italic,
    Code,
}
/// Does text typed exactly at the END of the mark join it, as in rich-text editors and the Peritext essay? Text typed just before a mark never
/// joins it, with one exception from the essay: at the start of a paragraph there is no preceding character, so a growing mark covers it too.
pub(crate) fn expands(k: MarkKind) -> bool {
    match k {
        MarkKind::Bold | MarkKind::Italic => true,
        MarkKind::Link | MarkKind::Code => false,
    }
}
/// A boundary gap: right AFTER `id` or right BEFORE it. `id == None` means the start (for a start anchor) or end (for an end anchor) of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gap {
    pub(crate) id: Option<Id>,
    pub(crate) after: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MarkSpec {
    pub(crate) start: Gap,
    pub(crate) end: Gap,
    pub(crate) kind: MarkKind,
    pub(crate) value: Option<String>,
    pub(crate) remove: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Lww<T> {
    stamp: Stamp,
    pub(crate) val: T,
}
impl<T: Clone> Lww<T> {
    pub(crate) fn set(&mut self, s: Stamp, v: &T) {
        if s > self.stamp {
            self.stamp = s;
            self.val = v.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_and_italic_grow_at_the_end_links_and_code_do_not() {
        assert!(expands(MarkKind::Bold) && expands(MarkKind::Italic));
        assert!(!expands(MarkKind::Link) && !expands(MarkKind::Code));
    }

    #[test]
    fn the_register_keeps_the_newest_stamp_in_any_arrival_order() {
        let mut a = Lww::<Kind>::default();
        a.set((2, 1), &Kind::Quote);
        a.set((1, 9), &Kind::Code); // older Lamport time: ignored
        let mut b = Lww::<Kind>::default();
        b.set((1, 9), &Kind::Code);
        b.set((2, 1), &Kind::Quote);
        assert_eq!((a.val, b.val), (Kind::Quote, Kind::Quote));
        // equal Lamport times: the replica id breaks the tie
        a.set((2, 2), &Kind::Todo);
        assert_eq!(a.val, Kind::Todo);
    }

    #[test]
    fn a_version_vector_is_below_another_only_entry_by_entry() {
        let a: Vv = [(1, 2), (2, 1)].into();
        let b: Vv = [(1, 3), (2, 1), (3, 5)].into();
        assert!(vle(&a, &b) && !vle(&b, &a));
        assert_eq!(vget(&a, 3), 0);
    }
}
