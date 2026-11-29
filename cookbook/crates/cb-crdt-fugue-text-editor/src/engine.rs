//! What both engines share: character ids, the two kinds of op, cursor anchors with their stickiness, and the
//! `Engine` trait that Fugue and YATA implement, so every check runs on both.

pub(crate) type Rep = u32;
pub(crate) type Id = (Rep, u64);
pub(crate) const ROOT: Id = (u32::MAX, 0); // "start of document" / "no parent"
pub(crate) const END: Id = (u32::MAX, 1); // "end of document" (right origin)

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Op {
    /// `a` = Fugue parent / YATA left origin, `b` = YATA right origin (unused by Fugue), `side` = Fugue child side.
    Ins {
        id: Id,
        a: Id,
        b: Id,
        side: u8,
        ch: char,
    },
    Del {
        target: Id,
    },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stick {
    Left,  // cursor sits right AFTER `id` (None = document start)
    Right, // cursor sits right BEFORE `id` (None = document end)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub(crate) id: Option<Id>,
    pub(crate) stick: Stick,
}

pub(crate) trait Engine: Default {
    const NAME: &'static str;
    fn has(&self, id: Id) -> bool;
    /// Apply an op; returns false if a referenced id is missing (the caller buffers it). Idempotent.
    fn apply(&mut self, op: &Op) -> bool;
    fn local_insert(&mut self, id: Id, idx: usize, ch: char) -> Op;
    fn local_delete_id(&mut self, id: Id) -> Option<Op>;
    fn visible_ids(&self) -> Vec<Id>;
    fn text(&self) -> String;
    fn index_of(&self, a: &Anchor) -> usize;
    fn len(&self) -> usize {
        self.visible_ids().len()
    }
    /// Ids and chars of the visible range [idx, idx + n).
    fn chars_at(&self, idx: usize, n: usize) -> Vec<(Id, char)>;
    /// Panics if the engine's index structure disagrees with the CRDT's own definition of the order.
    fn check_structure(&self) {}
    fn anchor_at(&self, idx: usize, stick: Stick) -> Anchor {
        let v = self.visible_ids();
        let id = match stick {
            Stick::Left => idx.checked_sub(1).map(|i| v[i]),
            Stick::Right => v.get(idx).copied(),
        };
        Anchor { id, stick }
    }
}
