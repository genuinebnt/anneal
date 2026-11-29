//! The interval domain `[lo, hi]`, clamped to the i32 limits. Its widening jumps an unstable bound to the next
//! THRESHOLD (a constant from the program, or the i32 limit), so loops converge in a few steps.

use crate::domains::Dom;
use crate::lang::{I32MAX, I32MIN, Op};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Itv {
    Bot,
    R(i64, i64),
}
impl Dom for Itv {
    fn name() -> &'static str {
        "interval"
    }
    fn top() -> Self {
        Itv::R(I32MIN, I32MAX)
    }
    fn bot() -> Self {
        Itv::Bot
    }
    fn is_bot(&self) -> bool {
        *self == Itv::Bot
    }
    fn join(&self, o: &Self) -> Self {
        match (*self, *o) {
            (Itv::Bot, x) | (x, Itv::Bot) => x,
            (Itv::R(a, b), Itv::R(c, d)) => Itv::R(a.min(c), b.max(d)),
        }
    }
    fn meet(&self, o: &Self) -> Self {
        match (*self, *o) {
            (Itv::R(a, b), Itv::R(c, d)) if a.max(c) <= b.min(d) => Itv::R(a.max(c), b.min(d)),
            _ => Itv::Bot,
        }
    }
    fn widen(&self, o: &Self, th: &[i64]) -> Self {
        match (*self, *o) {
            (Itv::Bot, x) | (x, Itv::Bot) => x,
            (Itv::R(a, b), Itv::R(c, d)) => {
                // next threshold below / above the new bound; the i32 limits are always thresholds
                let lo = if c < a {
                    th.iter()
                        .copied()
                        .filter(|t| *t <= c)
                        .max()
                        .unwrap_or(I32MIN)
                        .max(I32MIN)
                } else {
                    a
                };
                let hi = if d > b {
                    th.iter()
                        .copied()
                        .filter(|t| *t >= d)
                        .min()
                        .unwrap_or(I32MAX)
                        .min(I32MAX)
                } else {
                    b
                };
                Itv::R(lo, hi)
            }
        }
    }
    fn range(lo: i64, hi: i64) -> Self {
        if lo > hi { Itv::Bot } else { Itv::R(lo, hi) }
    }
    fn bounds(&self) -> Option<(i64, i64)> {
        if let Itv::R(a, b) = *self {
            Some((a, b))
        } else {
            None
        }
    }
    fn contains(&self, v: i64) -> bool {
        matches!(*self, Itv::R(a, b) if a <= v && v <= b)
    }
    fn excludes_zero(&self) -> bool {
        !self.contains(0)
    }
    fn binop(op: Op, a: &Self, b: &Self) -> (Self, bool) {
        let (Itv::R(al, ah), Itv::R(bl, bh)) = (*a, *b) else {
            return (Itv::Bot, false);
        };
        let (lo, hi) = match op {
            Op::Add => (al + bl, ah + bh),
            Op::Sub => (al - bh, ah - bl),
            Op::Mul => {
                let p = [al * bl, al * bh, ah * bl, ah * bh];
                (*p.iter().min().unwrap(), *p.iter().max().unwrap())
            }
            Op::Div => {
                // split the divisor around zero; division by exactly zero yields 0 in our semantics
                let mut r = if bl <= 0 && 0 <= bh {
                    Itv::R(0, 0)
                } else {
                    Itv::Bot
                };
                for (l, h) in [(bl.max(1), bh), (bl, bh.min(-1))] {
                    if l <= h {
                        let q = [al / l, al / h, ah / l, ah / h];
                        r = r.join(&Itv::R(*q.iter().min().unwrap(), *q.iter().max().unwrap()));
                    }
                }
                let Itv::R(l, h) = r else {
                    return (Itv::Bot, false);
                };
                (l, h)
            }
        };
        if lo < I32MIN || hi > I32MAX {
            (Itv::top(), true)
        } else {
            (Itv::R(lo, hi), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widening_jumps_to_the_next_threshold_and_then_to_the_i32_limit() {
        let th = [0, 10, 100];
        assert_eq!(Itv::R(0, 1).widen(&Itv::R(0, 2), &th), Itv::R(0, 10));
        assert_eq!(Itv::R(0, 10).widen(&Itv::R(0, 11), &th), Itv::R(0, 100));
        assert_eq!(
            Itv::R(0, 100).widen(&Itv::R(0, 101), &th),
            Itv::R(0, I32MAX)
        );
        assert_eq!(Itv::R(0, 5).widen(&Itv::R(-1, 5), &th), Itv::R(I32MIN, 5));
    }

    #[test]
    fn a_divisor_that_may_be_zero_adds_zero_to_the_result() {
        let (q, ovf) = Itv::binop(Op::Div, &Itv::R(10, 20), &Itv::R(-1, 2));
        assert!(q.contains(0) && q.contains(-20) && q.contains(20), "{q:?}");
        assert!(!ovf);
    }

    #[test]
    fn a_result_past_i32_is_top_and_flags_the_overflow() {
        let big = Itv::R(0, I32MAX);
        assert_eq!(Itv::binop(Op::Add, &big, &Itv::R(1, 1)), (Itv::top(), true));
    }
}
