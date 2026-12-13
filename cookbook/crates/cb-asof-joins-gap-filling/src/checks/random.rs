//! The seeded random generator the checks use, and random event streams.

use crate::events::Ev;

/// A small xorshift generator: the same seed gives the same cases on every run.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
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
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub(crate) fn rand_events(rng: &mut Rng, max_n: u64, span: i64, keys: u64) -> Vec<Ev> {
    (0..rng.below(max_n))
        .map(|_| Ev {
            ts: rng.range(0, span),
            key: rng.below(keys) as u32,
            val: if rng.chance(15) {
                f64::NAN
            } else {
                rng.range(-9, 9) as f64
            },
        })
        .collect()
}
