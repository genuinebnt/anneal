//! The sign domain: a set of {negative, zero, positive}, kept as a 3-bit mask. Coarse, but it proves some
//! divisions safe and some additions overflow-free.

use crate::domains::Dom;
use crate::lang::{I32MAX, I32MIN, Op};

const NEG: u8 = 1;
const ZERO: u8 = 2;
const POS: u8 = 4;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Sign(u8);
fn sign_of(k: i64) -> u8 {
    [NEG, ZERO, POS][(k.signum() + 1) as usize]
}
fn signs(s: u8) -> impl Iterator<Item = u8> {
    [NEG, ZERO, POS].into_iter().filter(move |b| s & b != 0)
}
impl Dom for Sign {
    fn name() -> &'static str {
        "sign"
    }
    fn top() -> Self {
        Sign(7)
    }
    fn bot() -> Self {
        Sign(0)
    }
    fn is_bot(&self) -> bool {
        self.0 == 0
    }
    fn join(&self, o: &Self) -> Self {
        Sign(self.0 | o.0)
    }
    fn meet(&self, o: &Self) -> Self {
        Sign(self.0 & o.0)
    }
    fn range(lo: i64, hi: i64) -> Self {
        if lo > hi {
            return Sign(0);
        }
        Sign(
            (if lo < 0 { NEG } else { 0 })
                | (if lo <= 0 && hi >= 0 { ZERO } else { 0 })
                | (if hi > 0 { POS } else { 0 }),
        )
    }
    fn bounds(&self) -> Option<(i64, i64)> {
        if self.0 == 0 {
            return None;
        }
        let lo = if self.0 & NEG != 0 {
            I32MIN
        } else if self.0 & ZERO != 0 {
            0
        } else {
            1
        };
        let hi = if self.0 & POS != 0 {
            I32MAX
        } else if self.0 & ZERO != 0 {
            0
        } else {
            -1
        };
        Some((lo, hi))
    }
    fn contains(&self, v: i64) -> bool {
        self.0 & sign_of(v) != 0
    }
    fn excludes_zero(&self) -> bool {
        self.0 & ZERO == 0
    }
    fn binop(op: Op, a: &Self, b: &Self) -> (Self, bool) {
        if a.0 == 0 || b.0 == 0 {
            return (Sign(0), false);
        }
        let mut r = 0u8;
        for x in signs(a.0) {
            for y in signs(b.0) {
                r |= match op {
                    Op::Add => add1(x, y),
                    Op::Sub => add1(x, neg1(y)),
                    Op::Mul => {
                        if x == ZERO || y == ZERO {
                            ZERO
                        } else if x == y {
                            POS
                        } else {
                            NEG
                        }
                    }
                    Op::Div => {
                        if y == ZERO || x == ZERO {
                            ZERO
                        } else if x == y {
                            ZERO | POS
                        } else {
                            ZERO | NEG
                        }
                    }
                };
            }
        }
        let (a, b) = (a.0, b.0);
        let no_pos = |s: u8| s & POS == 0;
        let no_neg = |s: u8| s & NEG == 0;
        let safe = match op {
            Op::Add => {
                a == ZERO || b == ZERO || (no_pos(a) && no_neg(b)) || (no_neg(a) && no_pos(b))
            }
            Op::Sub => b == ZERO || (no_neg(a) && no_neg(b)),
            Op::Mul => a == ZERO || b == ZERO,
            Op::Div => !(a & NEG != 0 && b & NEG != 0), // only MIN / -1 overflows
        };
        if safe {
            (Sign(r), false)
        } else {
            (Sign(7), true)
        }
    }
}
fn neg1(s: u8) -> u8 {
    match s {
        NEG => POS,
        POS => NEG,
        z => z,
    }
}
fn add1(x: u8, y: u8) -> u8 {
    match (x, y) {
        (ZERO, s) | (s, ZERO) => s,
        (NEG, NEG) => NEG,
        (POS, POS) => POS,
        _ => 7,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_divide_like_the_rule_of_signs() {
        let (neg, pos) = (Sign::range(-5, -1), Sign::range(1, 5));
        // pos / neg is never positive, and cannot overflow (only MIN / -1 does)
        assert_eq!(Sign::binop(Op::Div, &pos, &neg), (Sign(ZERO | NEG), false));
        // neg * neg is positive in maths, but may wrap: the domain must answer top and flag it
        assert_eq!(Sign::binop(Op::Mul, &neg, &neg), (Sign::top(), true));
    }

    #[test]
    fn only_a_zero_operand_proves_a_product_cannot_overflow() {
        let (zero, pos) = (Sign::constant(0), Sign::range(1, 5));
        assert_eq!(Sign::binop(Op::Mul, &zero, &pos), (zero, false));
        assert!(Sign::binop(Op::Mul, &pos, &pos).1);
    }

    #[test]
    fn a_positive_divisor_excludes_zero() {
        assert!(Sign::range(1, 9).excludes_zero());
        assert!(!Sign::range(0, 9).excludes_zero());
    }
}
