//! The reduced product Interval x Parity. Each component tightens the other: an even `[1,6]` becomes `[2,6]`, and a
//! singleton interval fixes the parity. It proves an overflow absent when EITHER side does.

use crate::domains::{Dom, Itv, Par};
use crate::lang::Op;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Prod(pub(crate) Itv, pub(crate) Par);
impl Prod {
    /// The reduction: each component tightens the other.
    pub(crate) fn reduce(self) -> Prod {
        let Prod(i, p) = self;
        let (Itv::R(mut lo, mut hi), true) = (i, p.0 != 0) else {
            return Prod(Itv::Bot, Par(0));
        };
        if p.0 != 3 {
            let want = if p.0 == 1 { 0 } else { 1 };
            if lo.rem_euclid(2) != want {
                lo += 1;
            }
            if hi.rem_euclid(2) != want {
                hi -= 1;
            }
        }
        if lo > hi {
            return Prod(Itv::Bot, Par(0));
        }
        let p = if lo == hi {
            p.meet(&Par::range(lo, lo))
        } else {
            p
        };
        if p.is_bot() {
            Prod(Itv::Bot, Par(0))
        } else {
            Prod(Itv::R(lo, hi), p)
        }
    }
}
impl Dom for Prod {
    fn name() -> &'static str {
        "interval x parity"
    }
    fn top() -> Self {
        Prod(Itv::top(), Par::top())
    }
    fn bot() -> Self {
        Prod(Itv::Bot, Par(0))
    }
    fn is_bot(&self) -> bool {
        self.0.is_bot()
    }
    fn join(&self, o: &Self) -> Self {
        Prod(self.0.join(&o.0), self.1.join(&o.1))
    }
    fn meet(&self, o: &Self) -> Self {
        Prod(self.0.meet(&o.0), self.1.meet(&o.1)).reduce()
    }
    fn widen(&self, o: &Self, th: &[i64]) -> Self {
        Prod(self.0.widen(&o.0, th), self.1.join(&o.1)) // no reduction here: it could undo the jump and delay convergence
    }
    fn range(lo: i64, hi: i64) -> Self {
        Prod(Itv::range(lo, hi), Par::range(lo, hi)).reduce()
    }
    fn bounds(&self) -> Option<(i64, i64)> {
        self.0.bounds()
    }
    fn contains(&self, v: i64) -> bool {
        self.0.contains(v) && self.1.contains(v)
    }
    fn excludes_zero(&self) -> bool {
        self.0.excludes_zero() || self.1.excludes_zero()
    }
    fn binop(op: Op, a: &Self, b: &Self) -> (Self, bool) {
        let (ri, oi) = Itv::binop(op, &a.0, &b.0);
        let (rp, op_) = Par::binop(op, &a.1, &b.1);
        (Prod(ri, rp).reduce(), oi && op_) // proved overflow-free if EITHER component proves it
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_even_parity_tightens_both_ends_of_the_interval() {
        assert_eq!(
            Prod(Itv::R(1, 7), Par(1)).reduce(),
            Prod(Itv::R(2, 6), Par(1))
        );
    }

    #[test]
    fn a_singleton_interval_fixes_the_parity_and_a_clash_is_bottom() {
        assert_eq!(Prod(Itv::R(3, 3), Par::top()).reduce().1, Par(2));
        assert!(Prod(Itv::R(3, 3), Par(1)).reduce().is_bot());
    }

    #[test]
    fn either_component_can_prove_a_division_safe() {
        let odd = Prod(Itv::R(-9, 11), Par(2));
        assert!(odd.excludes_zero());
        assert!(!Prod(Itv::R(-9, 11), Par::top()).excludes_zero());
    }
}
