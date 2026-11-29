//! The seeded generator, and random tables (with NULLs and duplicates), operators, aggregates, subquery bodies and
//! shapes for the differential test.

use crate::expr::{AggFn, Op, Row, V, cmp, col, outer};
use crate::shapes::{Body, Shape};

/// A small xorshift generator: the same seed gives the same cases on every run.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n.max(1)
    }
}

fn rand_v(rng: &mut Rng) -> V {
    if rng.below(5) == 0 {
        None
    } else {
        Some(rng.below(4) as i64)
    }
}
pub(crate) fn rand_table(rng: &mut Rng, max: u64) -> Vec<Row> {
    let n = rng.below(max + 1);
    (0..n).map(|_| vec![rand_v(rng), rand_v(rng)]).collect()
}
fn rand_op(rng: &mut Rng) -> Op {
    [Op::Eq, Op::Ne, Op::Lt, Op::Le, Op::Gt, Op::Ge][rng.below(6) as usize]
}
fn rand_agg(rng: &mut Rng) -> AggFn {
    [
        AggFn::CountStar,
        AggFn::Count,
        AggFn::Sum,
        AggFn::Min,
        AggFn::Max,
    ][rng.below(5) as usize]
}
pub(crate) fn rand_body(rng: &mut Rng) -> Body {
    let corr = match rng.below(9) {
        0..=4 => cmp(Op::Eq, col(0), outer(0)), // the common case: s.c = r.a
        5 => cmp(Op::Lt, col(0), outer(0)),     // inequality correlation
        6 => cmp(Op::Eq, col(1), outer(1)),     // s.d = r.b
        7 => cmp(Op::Gt, col(1), outer(1)),
        _ => cmp(Op::Eq, col(0), outer(1)),
    };
    Body {
        corr,
        local: (rng.below(3) == 0).then(|| rng.below(3) as i64),
        union2: (rng.below(5) == 0).then(|| cmp(Op::Eq, col(0), outer(1))),
        selfjoin: rng.below(5) == 0,
    }
}
pub(crate) fn rand_shape(rng: &mut Rng, i: usize) -> Shape {
    match i % 10 {
        0 => Shape::ScalarWhere(rand_agg(rng), rand_op(rng)),
        1 => Shape::ScalarSelect(rand_agg(rng)),
        2 => Shape::Exists,
        3 => Shape::NotExists,
        4 => Shape::In,
        5 => Shape::NotIn,
        6 => Shape::Any(rand_op(rng)),
        7 => Shape::All(rand_op(rng)),
        8 => Shape::Lateral,
        _ => Shape::LeftLateral,
    }
}
