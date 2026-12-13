//! Commit-timestamp lookup and visibility.
//!
//! A version's `begin` and `end` hold a timestamp, infinity, or `Tx(id)`. A reader resolves `Tx(id)` through the
//! TRANSACTION TABLE (id -> timestamp and Active/Committed/Aborted), so a commit is O(1) and never rewrites the
//! versions it wrote. A version is visible at `ts` if begin <= ts < end after resolution; a transaction always sees its
//! own uncommitted versions (read-your-writes), and another's in its past is a [`Vis::Conflict`].

use std::collections::HashMap;

use crate::Ts;

/// A version's `begin` or `end`: a timestamp, infinity, or the id of the transaction that wrote it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stamp {
    Inf,
    Ts(Ts),
    Tx(usize),
}

/// Where a transaction is in its life.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TxState {
    Active,
    Committed,
    Aborted,
}

/// A transaction-table entry: the transaction's timestamp and state.
#[derive(Clone, Copy)]
pub struct Entry {
    pub ts: Ts,
    pub state: TxState,
}
/// The transaction table: id -> entry.
pub type TxTable = HashMap<usize, Entry>;

/// The timestamp and state behind a stamp; `None` for infinity or an unknown id.
pub(crate) fn resolve(tt: &TxTable, s: Stamp) -> Option<(Ts, TxState)> {
    match s {
        Stamp::Inf => None,
        Stamp::Ts(t) => Some((t, TxState::Committed)),
        Stamp::Tx(id) => tt.get(&id).map(|e| (e.ts, e.state)),
    }
}

/// Whether a reader may see a version.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Vis {
    Yes,
    No,
    Conflict,
}

/// begin <= ts < end after resolving transaction ids; uncommitted data of others in our past is a Conflict (we would have to wait).
pub fn visible(tt: &TxTable, me: usize, ts: Ts, begin: Stamp, end: Stamp) -> Vis {
    if begin != Stamp::Tx(me) {
        match resolve(tt, begin) {
            Some((b, TxState::Committed)) if b <= ts => {}
            Some((b, TxState::Active)) if b <= ts => return Vis::Conflict,
            _ => return Vis::No,
        }
    }
    match end {
        Stamp::Inf => Vis::Yes,
        Stamp::Tx(id) if id == me => Vis::No,
        _ => match resolve(tt, end) {
            Some((e, TxState::Committed)) => {
                if e > ts {
                    Vis::Yes
                } else {
                    Vis::No
                }
            }
            Some((e, TxState::Active)) => {
                if e > ts {
                    Vis::Yes
                } else {
                    Vis::Conflict
                }
            }
            _ => Vis::Yes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> TxTable {
        let e = |ts, state| Entry { ts, state };
        [
            (1, e(5, TxState::Committed)),
            (2, e(7, TxState::Active)),
            (3, e(4, TxState::Aborted)),
        ]
        .into()
    }

    #[test]
    fn begin_le_ts_lt_end_after_resolving_transaction_ids() {
        let tt = table();
        assert_eq!(
            visible(&tt, 9, 5, Stamp::Tx(1), Stamp::Inf),
            Vis::Yes,
            "committed at 5, read at 5"
        );
        assert_eq!(
            visible(&tt, 9, 4, Stamp::Tx(1), Stamp::Inf),
            Vis::No,
            "committed after the snapshot"
        );
        assert_eq!(
            visible(&tt, 9, 6, Stamp::Ts(0), Stamp::Tx(1)),
            Vis::No,
            "superseded at 5"
        );
        assert_eq!(
            visible(&tt, 9, 6, Stamp::Tx(3), Stamp::Inf),
            Vis::No,
            "aborted writes are never seen"
        );
    }

    #[test]
    fn own_writes_are_visible_and_others_uncommitted_ones_conflict() {
        let tt = table();
        assert_eq!(
            visible(&tt, 2, 7, Stamp::Tx(2), Stamp::Inf),
            Vis::Yes,
            "read-your-writes"
        );
        assert_eq!(
            visible(&tt, 2, 7, Stamp::Ts(0), Stamp::Tx(2)),
            Vis::No,
            "and not the version it replaced"
        );
        assert_eq!(visible(&tt, 9, 8, Stamp::Tx(2), Stamp::Inf), Vis::Conflict);
        assert_eq!(resolve(&tt, Stamp::Inf), None);
    }
}
