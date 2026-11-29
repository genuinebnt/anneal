//! Seeded randomness for the checks: the generator and the random label sets, matchers and write batches the
//! workloads use.

use crate::codec::STALE;
use crate::matchers::{Labels, Matcher, Op, labels};

/// A xorshift64* generator: small, fast and the same on every machine.
pub struct Rng(u64);
impl Rng {
    /// A generator seeded with `seed` (which must not be 0).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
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
    pub(crate) fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------- workloads
const NAMES: [&str; 3] = ["cpu", "mem", "disk"];
const HOSTS: [&str; 6] = ["h0", "h1", "h2", "h3", "h4", "h5"];

fn rand_labels(rng: &mut Rng) -> Labels {
    let mut tags = vec![("host", *rng.pick(&HOSTS))];
    if rng.chance(50) {
        tags.push(("dc", *rng.pick(&["a", "b"])));
    }
    labels(rng.pick(&NAMES), &tags)
}
pub(crate) fn rand_matchers(rng: &mut Rng) -> Vec<Matcher> {
    let mut out = vec![];
    for _ in 0..rng.below(3) {
        let (name, pool): (&str, &[&str]) = match rng.below(4) {
            0 => ("__name__", &["cpu", "mem", "disk", "net"]),
            1 => ("host", &["h0", "h1", "h5", "h9", ""]),
            2 => ("dc", &["a", "b", "c", ""]),
            _ => ("zone", &["z", ""]), // label no series has
        };
        let re_pool = [
            "h.", "h1|h2", "c.*", ".*", "a|", "", "d?c?", ".+", "m.m|cpu", "h0|h3|",
        ];
        let m = match rng.below(4) {
            0 => Matcher::new(name, Op::Eq, rng.pick(pool)),
            1 => Matcher::new(name, Op::Neq, rng.pick(pool)),
            2 => Matcher::new(name, Op::Re, rng.pick(&re_pool)),
            _ => Matcher::new(name, Op::Nre, rng.pick(&re_pool)),
        };
        out.push(m.unwrap());
    }
    out
}
pub(crate) fn rand_batch(rng: &mut Rng, base: i64) -> Vec<(Labels, i64, f64)> {
    (0..1 + rng.below(6))
        .map(|_| {
            let t = if rng.chance(60) {
                base + rng.range(0, 10)
            } else {
                rng.range(0, 300)
            }; // mostly "now", sometimes far in the past
            let v = match rng.below(40) {
                0 => f64::NAN,
                1 => f64::from_bits(STALE),
                _ => rng.range(0, 100) as f64,
            };
            (rand_labels(rng), t, v)
        })
        .collect()
}
