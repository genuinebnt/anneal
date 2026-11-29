//! Part 1's vocabulary: the toy page store (16 pages x 512 slots), the commands a transaction runs, the slot-level
//! operations physiological records carry, the log records of all three schemes, and the checkpoint policies.

pub(crate) const SLOTS: usize = 512;
pub(crate) const NPAGES: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Page {
    pub(crate) lsn: u64,
    pub(crate) v: Vec<i64>,
}

pub(crate) fn blank_pages() -> Vec<Page> {
    vec![
        Page {
            lsn: 0,
            v: vec![0; SLOTS]
        };
        NPAGES
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Add(usize, i64),
    Set(usize, i64),
    /// value = next sequence number: NONDETERMINISTIC (aborted transactions consume numbers too)
    SetSeq(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SlotOp {
    Add(i64),
    Set { before: i64, after: i64 },
}

impl SlotOp {
    pub(crate) fn inverse(self) -> SlotOp {
        match self {
            SlotOp::Add(d) => SlotOp::Add(-d),
            SlotOp::Set { before, after } => SlotOp::Set {
                before: after,
                after: before,
            },
        }
    }
    pub(crate) fn apply(self, v: i64) -> i64 {
        match self {
            SlotOp::Add(d) => v + d,
            SlotOp::Set { after, .. } => after,
        }
    }
    pub(crate) fn undo(self, v: i64) -> i64 {
        self.inverse().apply(v)
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Rec {
    Begin {
        lsn: u64,
        tx: u32,
    },
    Commit {
        lsn: u64,
        tx: u32,
    },
    End {
        lsn: u64,
        tx: u32,
    },
    Phys {
        lsn: u64,
        tx: u32,
        page: usize,
        before: Vec<i64>,
        after: Vec<i64>,
        clr: bool,
    },
    Physio {
        lsn: u64,
        tx: u32,
        page: usize,
        slot: usize,
        op: SlotOp,
        clr: bool,
    },
    Logic {
        lsn: u64,
        tx: u32,
        ops: Vec<Op>,
    },
}

impl Rec {
    pub(crate) fn lsn(&self) -> u64 {
        match self {
            Rec::Begin { lsn, .. }
            | Rec::Commit { lsn, .. }
            | Rec::End { lsn, .. }
            | Rec::Phys { lsn, .. }
            | Rec::Physio { lsn, .. }
            | Rec::Logic { lsn, .. } => *lsn,
        }
    }
    pub(crate) fn tx(&self) -> u32 {
        match self {
            Rec::Begin { tx, .. }
            | Rec::Commit { tx, .. }
            | Rec::End { tx, .. }
            | Rec::Phys { tx, .. }
            | Rec::Physio { tx, .. }
            | Rec::Logic { tx, .. } => *tx,
        }
    }
    /// Encoded size: header = lsn 8 + type 1 + tx 4.
    pub(crate) fn bytes(&self) -> usize {
        13 + match self {
            Rec::Begin { .. } | Rec::Commit { .. } | Rec::End { .. } => 0,
            Rec::Phys { before, after, .. } => 4 + 1 + (before.len() + after.len()) * 8,
            Rec::Physio { op, .. } => {
                4 + 2 + 1 + 1 + if matches!(op, SlotOp::Add(_)) { 8 } else { 16 }
            }
            Rec::Logic { ops, .. } => 2 + ops.len() * 13,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Scheme {
    Physical,
    Physiological,
    Logical,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Ck {
    None,
    Blocking,
    Sharp,
    Fuzzy,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_operation_undoes_what_it_applied() {
        for op in [
            SlotOp::Add(-7),
            SlotOp::Set {
                before: 3,
                after: 9,
            },
        ] {
            let before = if matches!(op, SlotOp::Set { .. }) {
                3
            } else {
                40
            };
            assert_eq!(op.undo(op.apply(before)), before, "{op:?}");
            assert_eq!(op.inverse().inverse(), op);
        }
    }

    #[test]
    fn a_physiological_record_is_tiny_and_a_physical_one_carries_two_pages() {
        let physio = Rec::Physio {
            lsn: 1,
            tx: 1,
            page: 0,
            slot: 4,
            op: SlotOp::Add(1),
            clr: false,
        };
        assert_eq!(physio.bytes(), 29, "about 30 bytes, as the header says");
        let phys = Rec::Phys {
            lsn: 1,
            tx: 1,
            page: 0,
            before: vec![0; SLOTS],
            after: vec![0; SLOTS],
            clr: false,
        };
        assert_eq!(phys.bytes(), 13 + 5 + 2 * SLOTS * 8, "two 4 KB page images");
        assert_eq!(Rec::Commit { lsn: 9, tx: 2 }.bytes(), 13, "a header only");
    }
}
