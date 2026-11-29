//! The parity domain: a set of {even, odd}, kept as a 2-bit mask. It cannot bound anything, but it knows that
//! `2*k + 1` is never zero, which intervals cannot.

use crate::domains::Dom;
use crate::lang::{I32MAX, I32MIN, Op};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Par(pub(crate) u8); // bit0 even, bit1 odd
impl Dom for Par {
    fn name() -> &'static str {
        "parity"
    }
    fn top() -> Self {
        Par(3)
    }
    fn bot() -> Self {
        Par(0)
    }
    fn is_bot(&self) -> bool {
        self.0 == 0
    }
    fn join(&self, o: &Self) -> Self {
        Par(self.0 | o.0)
    }
    fn meet(&self, o: &Self) -> Self {
        Par(self.0 & o.0)
    }
    fn range(lo: i64, hi: i64) -> Self {
        if lo > hi {
            Par(0)
        } else if lo == hi {
            Par(1 << lo.rem_euclid(2))
        } else {
            Par(3)
        }
    }
    fn bounds(&self) -> Option<(i64, i64)> {
        if self.0 == 0 {
            None
        } else {
            Some((I32MIN, I32MAX))
        }
    }
    fn contains(&self, v: i64) -> bool {
        self.0 >> v.rem_euclid(2) & 1 == 1
    }
    fn excludes_zero(&self) -> bool {
        self.0 == 2
    }
    fn binop(op: Op, a: &Self, b: &Self) -> (Self, bool) {
        if a.0 == 0 || b.0 == 0 {
            return (Par(0), false);
        }
        if op == Op::Div {
            return (Par(3), true);
        }
        let mut r = 0;
        for x in 0..2u8 {
            for y in 0..2u8 {
                if a.0 >> x & 1 == 1 && b.0 >> y & 1 == 1 {
                    let p = if op == Op::Mul { x & y } else { x ^ y };
                    r |= 1 << p;
                }
            }
        }
        (Par(r), true) // wrapping mod 2^32 preserves parity, but we can never prove "no overflow"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_k_plus_one_is_odd_so_never_zero() {
        let k = Par::top();
        let two_k = Par::binop(Op::Mul, &k, &Par::constant(2)).0;
        let odd = Par::binop(Op::Add, &two_k, &Par::constant(1)).0;
        assert_eq!(odd, Par(2));
        assert!(odd.excludes_zero());
    }

    #[test]
    fn parity_never_proves_an_operation_overflow_free() {
        assert!(Par::binop(Op::Add, &Par::constant(0), &Par::constant(0)).1);
    }
}
