//! The seeded generator, random structured programs and their inputs, and random affine nests. Each check seeds
//! its own generator, so it sees the same programs on every run.

use crate::front::{E, S};
use crate::ir::{ALEN, BOp, NARR};
use crate::nests::{AStmt, Acc, Mem2, Sub};

/// A seeded xorshift generator.
pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn gen_expr(r: &mut Rng, ivs: &[usize], depth: usize) -> E {
    if depth == 0 || r.chance(35) {
        return match r.below(10) {
            0..=3 if !ivs.is_empty() => E::V(ivs[r.below(ivs.len() as u64) as usize]),
            4..=7 => E::V(r.below(8) as usize),
            _ => E::C(r.range(0, 6)),
        };
    }
    match r.below(10) {
        0 if !ivs.is_empty() => E::Bin(
            BOp::Mul,
            Box::new(E::V(ivs[0])),
            Box::new(E::C(r.range(2, 8))),
        ),
        0..=6 => {
            let op =
                [BOp::Add, BOp::Sub, BOp::Mul, BOp::And, BOp::Lt, BOp::Eq][r.below(6) as usize];
            E::Bin(
                op,
                Box::new(gen_expr(r, ivs, depth - 1)),
                Box::new(gen_expr(r, ivs, depth - 1)),
            )
        }
        _ => {
            let (ix, m) = gen_idx(r, ivs);
            E::Ld(r.below(NARR as u64) as usize, Box::new(ix), m)
        }
    }
}
/// Mostly counter-based indices (`i + c`, may trap) so there is something for bounds hoisting; otherwise masked (never traps).
fn gen_idx(r: &mut Rng, ivs: &[usize]) -> (E, bool) {
    if !ivs.is_empty() && r.chance(60) {
        let iv = ivs[r.below(ivs.len() as u64) as usize];
        (
            E::Bin(BOp::Add, Box::new(E::V(iv)), Box::new(E::C(r.range(0, 3)))),
            false,
        )
    } else {
        (gen_expr(r, ivs, 1), true)
    }
}
pub(crate) fn gen_body(r: &mut Rng, ivs: &[usize], n: usize, depth: usize) -> Vec<S> {
    let mut out = vec![];
    for _ in 0..n {
        let roll = r.below(100);
        let s = match roll {
            0..=39 => S::Assign(2 + r.below(6) as usize, gen_expr(r, ivs, 2)),
            40..=59 => {
                let (ix, m) = gen_idx(r, ivs);
                S::Store(r.below(NARR as u64) as usize, ix, m, gen_expr(r, ivs, 2))
            }
            60..=77 if depth < 2 => {
                let iv = if depth == 0 { 8 } else { 9 };
                let mut inner = ivs.to_vec();
                inner.push(iv);
                let cnt = 1 + r.below(3) as usize;
                let hi = if r.chance(70) {
                    E::V(0)
                } else {
                    E::C(r.range(2, 9))
                };
                S::For {
                    iv,
                    lo: r.range(0, 1),
                    hi,
                    step: if r.chance(85) { 1 } else { 2 },
                    body: gen_body(r, &inner, cnt, depth + 1),
                }
            }
            78..=84 if depth < 2 => {
                let iv = if depth == 0 { 8 } else { 9 };
                let mut inner = ivs.to_vec();
                inner.push(iv);
                let cnt = 1 + r.below(3) as usize;
                S::DoWhile {
                    iv,
                    n: E::V(r.below(2) as usize),
                    body: gen_body(r, &inner, cnt, depth + 1),
                }
            }
            85..=92 if depth < 2 => {
                let cond = gen_expr(r, ivs, 1);
                let then_len = 1 + r.below(2) as usize;
                let then_body = gen_body(r, ivs, then_len, depth + 1);
                S::If(cond, then_body, gen_body(r, ivs, 1, depth + 1))
            }
            _ => S::Assign(2 + r.below(6) as usize, gen_expr(r, ivs, 1)),
        };
        out.push(s);
    }
    out
}
pub(crate) fn random_inputs(r: &mut Rng) -> (Vec<i64>, Vec<Vec<i64>>) {
    // Counter-based subscripts reach `bound - 1 + 3`: bounds up to 13 stay inside the 16 cells, larger ones can trap.
    // Both matter: without trapping runs "a trap must stay a trap" would be checked on nothing.
    let bound = |r: &mut Rng| {
        if r.chance(15) {
            r.range(14, 18)
        } else {
            r.range(0, 13)
        }
    };
    let regs = vec![bound(r), bound(r), r.range(0, 5), r.range(0, 5), 0, 1, 2, 3];
    let mem = (0..NARR)
        .map(|_| (0..ALEN).map(|_| r.range(-5, 20)).collect())
        .collect();
    (regs, mem)
}

fn rand_sub(r: &mut Rng, pref: usize, size: i64) -> Sub {
    match r.below(100) {
        0..=59 => Sub {
            var: Some(pref),
            off: r.range(-1, 1),
        },
        60..=84 => Sub {
            var: Some(1 - pref),
            off: r.range(-1, 1),
        },
        _ => Sub {
            var: None,
            off: r.range(1, size),
        },
    }
}
fn rand_acc(r: &mut Rng, size: i64) -> Acc {
    Acc {
        arr: r.below(2) as usize,
        sub: [rand_sub(r, 0, size), rand_sub(r, 1, size)],
    }
}
pub(crate) fn rand_stmt(r: &mut Rng, size: i64) -> AStmt {
    AStmt {
        w: rand_acc(r, size),
        reads: (0..1 + r.below(2)).map(|_| rand_acc(r, size)).collect(),
        k: r.range(0, 9),
    }
}
pub(crate) fn rand_mem(r: &mut Rng, size: i64) -> Mem2 {
    (0..2)
        .map(|_| {
            (0..(size + 2) * (size + 2))
                .map(|_| r.range(-9, 9))
                .collect()
        })
        .collect()
}
