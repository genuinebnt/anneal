//! VERSION STORAGE: where old versions live. Everything that differs between the four schemes is behind the
//! [`Storage`] trait, so the engine, the GC and the checks are written once.
//!
//! [`scan_chain`] is the lookup the full-version schemes share: walk versions until one is visible, counting steps.

use crate::Row;
use crate::storage::chain::Chain;
use crate::storage::delta::DeltaStore;
use crate::storage::time_travel::TimeTravel;
use crate::visibility::{Stamp, Vis};

mod chain; // append-only, O2N or N2O
mod delta; // newest row plus undo records
mod time_travel; // newest row plus a version table

#[derive(Clone)]
struct Ver {
    begin: Stamp,
    end: Stamp,
    row: Row,
}

/// What a lookup found: the visible row (if any), its `end`, whether it hit a conflict, and the steps it took.
pub struct Lookup {
    pub row: Option<Row>,
    pub(crate) end: Stamp,
    pub(crate) conflict: bool,
    pub(crate) steps: usize,
}

/// The visibility test a lookup asks about each (begin, end).
type VisFn<'a> = &'a mut dyn FnMut(Stamp, Stamp) -> Vis;
/// Whether an `end` stamp makes a version garbage.
type DeadFn<'a> = &'a dyn Fn(Stamp) -> bool;
/// Rewrites a stamp (a committed `Tx(id)` becomes its timestamp).
type FixFn<'a> = &'a dyn Fn(Stamp) -> Stamp;

/// A version storage scheme. Everything that differs between schemes is behind this trait.
pub trait Storage {
    fn name(&self) -> &'static str;
    fn load(&mut self, k: usize, row: Row);
    /// Find the version visible under `vis`, counting every version (or delta) examined.
    fn lookup(&mut self, k: usize, vis: VisFn) -> Lookup;
    fn newest(&self, k: usize) -> (Stamp, Row);
    /// Add a new newest version created by transaction `by`; the predecessor's `end` becomes `Tx(by)`.
    fn install(&mut self, k: usize, row: Row, by: usize);
    fn overwrite_newest(&mut self, k: usize, row: Row);
    /// Undo the newest version (abort): the predecessor becomes current again.
    fn rollback(&mut self, k: usize);
    /// Remove dead versions of one key and normalise stamps. Returns (examined, removed).
    fn clean_key(&mut self, k: usize, dead: DeadFn, fix: FixFn) -> (usize, usize);
    fn bytes(&self) -> usize;
    fn versions(&self) -> usize;
}

// Sizes: stamps are 8 bytes (tag in the top bit), pointer 8, a row 64.
const VER_BYTES: usize = 64 + 8 + 8 + 8;
const DELTA_BASE: usize = 8 + 8 + 8;
const DELTA_COL: usize = 16;

fn fix_ver(v: &mut Ver, fix: FixFn) {
    v.begin = fix(v.begin);
    v.end = fix(v.end);
}

fn scan_chain<'a>(it: impl Iterator<Item = &'a Ver>, vis: VisFn) -> Lookup {
    let mut l = Lookup {
        row: None,
        end: Stamp::Inf,
        conflict: false,
        steps: 0,
    };
    for v in it {
        l.steps += 1;
        match vis(v.begin, v.end) {
            Vis::Yes => {
                l.row = Some(v.row);
                l.end = v.end;
                return l;
            }
            Vis::Conflict => {
                l.conflict = true;
                return l;
            }
            Vis::No => {}
        }
    }
    l
}

/// The four version storage schemes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scheme {
    O2N,
    N2O,
    TimeTravel,
    Delta,
}
/// Every scheme, in table order.
pub(crate) const SCHEMES: [Scheme; 4] =
    [Scheme::O2N, Scheme::N2O, Scheme::TimeTravel, Scheme::Delta];

/// An empty store of scheme `s`.
pub fn make_store(s: Scheme) -> Box<dyn Storage> {
    match s {
        Scheme::O2N => Box::new(Chain {
            newest_first: false,
            chains: vec![],
        }),
        Scheme::N2O => Box::new(Chain {
            newest_first: true,
            chains: vec![],
        }),
        Scheme::TimeTravel => Box::new(TimeTravel {
            main: vec![],
            hist: vec![],
        }),
        Scheme::Delta => Box::new(DeltaStore {
            main: vec![],
            deltas: vec![],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::COLS;
    use crate::visibility::{Entry, TxState, TxTable, visible};

    fn row(v: i64) -> Row {
        let mut r = [0; COLS];
        r[2] = v;
        r
    }

    #[test]
    fn every_scheme_shows_each_snapshot_its_own_version_and_rolls_back() {
        for s in SCHEMES {
            let mut st = make_store(s);
            st.load(0, row(1));
            st.install(0, row(2), 7);
            let mut tt: TxTable = [(
                7,
                Entry {
                    ts: 3,
                    state: TxState::Committed,
                },
            )]
            .into();
            let at = |st: &mut Box<dyn Storage>, tt: &TxTable, ts| {
                st.lookup(0, &mut |b, e| visible(tt, 99, ts, b, e)).row
            };
            assert_eq!(at(&mut st, &tt, 2), Some(row(1)), "{}", st.name());
            assert_eq!(at(&mut st, &tt, 3), Some(row(2)), "{}", st.name());
            assert_eq!(st.versions(), 2);
            tt.get_mut(&7).unwrap().state = TxState::Aborted;
            st.rollback(0);
            assert_eq!(at(&mut st, &tt, 9), Some(row(1)), "{}: rollback", st.name());
            assert_eq!(st.newest(0).0, Stamp::Ts(0));
        }
    }

    #[test]
    fn clean_key_drops_a_dead_version_but_keeps_the_newest() {
        for s in SCHEMES {
            let mut st = make_store(s);
            st.load(0, row(1));
            st.install(0, row(2), 7);
            let (_, removed) = st.clean_key(0, &|end| end == Stamp::Tx(7), &|s| match s {
                Stamp::Tx(7) => Stamp::Ts(3),
                s => s,
            });
            assert_eq!((removed, st.versions()), (1, 1), "{}", st.name());
            assert_eq!(st.newest(0), (Stamp::Ts(3), row(2)));
        }
    }
}
