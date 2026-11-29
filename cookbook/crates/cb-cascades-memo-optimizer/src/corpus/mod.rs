//! Seeded randomness for the checks: the generator, random tables of rows, and random connected queries.

use crate::exec::Db;
use crate::query::{NCOL, Query, col_id};

/// A xorshift64 generator: small, fast and the same on every machine.
pub(crate) struct Rng(u64);
impl Rng {
    /// A generator seeded with `seed` (which must not be 0).
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n.max(1)
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub(crate) fn gen_db(q: &Query, rng: &mut Rng) -> Db {
    (0..q.n)
        .map(|t| {
            (0..q.nrows[t] as usize)
                .map(|_| std::array::from_fn(|c| rng.range(0, q.dom[t][c] - 1)))
                .collect()
        })
        .collect()
}

pub(crate) fn random_query(rng: &mut Rng, n: usize) -> Query {
    let nrows: Vec<f64> = (0..n).map(|_| rng.range(3, 20) as f64).collect();
    let dom: Vec<[i64; NCOL]> = (0..n)
        .map(|_| std::array::from_fn(|_| rng.range(2, 9)))
        .collect();
    let mut edges = vec![];
    for t in 1..n {
        edges.push((
            rng.below(t as u64) as usize,
            rng.below(3) as usize,
            t,
            rng.below(3) as usize,
        )); // random spanning tree: connected
    }
    for a in 0..n {
        for b in a + 1..n {
            if rng.chance(25) {
                edges.push((a, rng.below(3) as usize, b, rng.below(3) as usize)); // extra edges, sometimes parallel (residual predicates)
            }
        }
    }
    let mut filters = vec![];
    for _ in 0..rng.below(4) {
        let (t, c) = (rng.below(n as u64) as usize, rng.below(3) as usize);
        let lo = rng.range(0, dom[t][c] - 1);
        let hi = (lo + rng.range(0, dom[t][c] / 2)).min(dom[t][c] - 1);
        filters.push((t, c, lo, hi));
    }
    let order = if rng.chance(45) {
        Some(col_id(rng.below(n as u64) as usize, rng.below(3) as usize))
    } else {
        None
    };
    Query::new(nrows, dom, &edges, &filters, order)
}
