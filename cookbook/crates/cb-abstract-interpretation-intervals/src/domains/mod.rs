//! The abstract domain interface. A domain is a lattice (bottom, top, join, meet, an order) with widening, the
//! abstraction of a constant and a range, and an abstract version of each operation and each guard. The checks hold
//! every domain to the same contract: each abstract operation must over-approximate the concrete one.

// Read them in this order: the plain interval, the two masks, then their product.
mod interval; // [lo, hi] with threshold widening
mod parity; // {even, odd}
mod product; // Interval x Parity, reduced
mod sign; // {negative, zero, positive}

pub(crate) use interval::Itv;
pub(crate) use parity::Par;
pub(crate) use product::Prod;
pub(crate) use sign::Sign;

use std::fmt::Debug;

use crate::lang::{Cmp, Op};

pub(crate) trait Dom: Clone + PartialEq + Debug {
    fn name() -> &'static str;
    fn top() -> Self;
    fn bot() -> Self;
    fn is_bot(&self) -> bool;
    fn join(&self, o: &Self) -> Self;
    fn meet(&self, o: &Self) -> Self;
    fn leq(&self, o: &Self) -> bool {
        self.join(o) == *o
    }
    /// Widening: must over-approximate join and force stabilisation of ascending chains.
    fn widen(&self, o: &Self, _th: &[i64]) -> Self {
        self.join(o)
    }
    /// alpha of a single integer / of an interval of integers.
    fn constant(k: i64) -> Self {
        Self::range(k, k)
    }
    fn range(lo: i64, hi: i64) -> Self;
    /// Tightest [lo,hi] this value implies (None for bottom). Used by guards and by the checks.
    fn bounds(&self) -> Option<(i64, i64)>;
    fn contains(&self, v: i64) -> bool;
    fn excludes_zero(&self) -> bool;
    /// Abstract `op`; the flag says "this operation MAY overflow 32 bits" (the result already accounts for wrapping).
    fn binop(op: Op, a: &Self, b: &Self) -> (Self, bool);
    /// Refine a and b under the assumption `a cmp b` (default: go through bounds, which every domain can produce).
    fn assume(c: Cmp, a: &Self, b: &Self) -> (Self, Self) {
        let (Some((al, ah)), Some((bl, bh))) = (a.bounds(), b.bounds()) else {
            return (Self::bot(), Self::bot());
        };
        let ((a1, a2), (b1, b2)) = match c {
            Cmp::Lt => ((al, ah.min(bh - 1)), (bl.max(al + 1), bh)),
            Cmp::Le => ((al, ah.min(bh)), (bl.max(al), bh)),
            Cmp::Gt => ((al.max(bl + 1), ah), (bl, bh.min(ah - 1))),
            Cmp::Ge => ((al.max(bl), ah), (bl, bh.min(ah))),
            Cmp::Eq => ((al.max(bl), ah.min(bh)), (al.max(bl), ah.min(bh))),
            Cmp::Ne => {
                let cut = |lo: i64, hi: i64, o: (i64, i64)| {
                    if o.0 == o.1 && lo == o.0 {
                        (lo + 1, hi)
                    } else if o.0 == o.1 && hi == o.0 {
                        (lo, hi - 1)
                    } else {
                        (lo, hi)
                    }
                };
                (cut(al, ah, (bl, bh)), cut(bl, bh, (al, ah)))
            }
        };
        let r = |lo: i64, hi: i64, x: &Self| {
            if lo > hi {
                Self::bot()
            } else {
                x.meet(&Self::range(lo, hi))
            }
        };
        (r(a1, a2, a), r(b1, b2, b))
    }
}
