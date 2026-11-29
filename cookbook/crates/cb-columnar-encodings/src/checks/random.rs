//! The seeded generator, dense columns in nine shapes (constant, low cardinality, runs, sorted, ticks, random, wrapping
//! stress), nullable columns and random predicates.

use crate::segment::BLOCK;

/// A small xorshift generator: the same seed gives the same cases on every run.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

// ---------- data generators ----------
pub(crate) fn gen_dense(rng: &mut Rng, n: usize, shape: u64) -> Vec<i64> {
    let mut v = Vec::with_capacity(n);
    let base = rng.next() as i64 >> rng.below(60);
    match shape {
        0 => v.resize(n, base),
        1 => {
            let pool: Vec<i64> = (0..1 + rng.below(30))
                .map(|_| base.wrapping_add(rng.below(1 << 20) as i64))
                .collect();
            v.extend((0..n).map(|_| pool[rng.below(pool.len() as u64) as usize]));
        }
        2 => {
            let mut cur = base;
            while v.len() < n {
                let run = 1 + rng.below(200) as usize;
                v.extend(std::iter::repeat_n(cur, run.min(n - v.len())));
                cur = cur.wrapping_add(rng.below(5) as i64 - 2);
            }
        }
        3 => {
            let mut cur = base;
            v.extend((0..n).map(|_| {
                cur = cur.wrapping_add(rng.below(10) as i64);
                cur
            }));
        }
        4 => {
            let (step, jitter) = (1 + rng.below(1000) as i64, rng.below(4));
            v.extend(
                (0..n as i64).map(|i| base.wrapping_add(i * step + rng.below(jitter + 1) as i64)),
            );
        }
        5 => v.extend((0..n).map(|_| base.wrapping_add(rng.below(1000) as i64))),
        6 => v.extend((0..n).map(|_| rng.next() as i64)),
        7 => v.extend((0..n).map(|i| if i % 2 == 0 { i64::MIN } else { i64::MAX })), // wrapping stress
        _ => v.extend((0..n).map(|_| [i64::MIN, i64::MAX, 0, -1, 1][rng.below(5) as usize])),
    }
    v
}

pub(crate) fn gen_nullable(rng: &mut Rng) -> Vec<Option<i64>> {
    let n = match rng.below(8) {
        0 => rng.below(4) as usize,
        1 => BLOCK + rng.below(3) as usize - 1, // around a block boundary
        _ => rng.below(3500) as usize,
    };
    let dense = {
        let s = rng.below(9);
        gen_dense(rng, n, s)
    };
    let null_pct = [0, 0, 5, 50, 100][rng.below(5) as usize];
    dense
        .into_iter()
        .map(|v| (!rng.chance(null_pct)).then_some(v))
        .collect()
}

pub(crate) fn random_pred(rng: &mut Rng, col: &[Option<i64>]) -> (i64, i64) {
    let pick = |rng: &mut Rng| {
        col.iter()
            .flatten()
            .nth(rng.below(col.len() as u64) as usize)
            .copied()
    };
    let (a, b) = (pick(rng).unwrap_or(0), pick(rng).unwrap_or(1));
    match rng.below(7) {
        0 => (a, a),                                        // equality
        1 => (a.min(b), a.max(b)),                          // range between two values
        2 => (i64::MIN, a),                                 // <=
        3 => (a, i64::MAX),                                 // >=
        4 => (a.max(b), a.min(b).saturating_sub(1)),        // empty (lo > hi) most of the time
        5 => (i64::MIN, i64::MAX),                          // everything non-null
        _ => (a.saturating_add(1), a.saturating_add(1000)), // just beside a value
    }
}
