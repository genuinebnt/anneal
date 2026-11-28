//! Small shared pieces: the NULL sentinel, a row, a seeded xorshift RNG and a Zipf sampler for skewed data.

/// The NULL value (a sentinel). Arithmetic with NULL gives NULL, and every comparison with NULL is false.
pub const NULL: i64 = i64::MIN; // NULL sentinel; every comparison with NULL is false
/// A condition holds only for a non-zero value that is not NULL. (There is no NOT here, so UNKNOWN may be treated as false.)
pub(crate) fn truthy(v: i64) -> bool {
    v != 0 && v != NULL
}
/// One row: a value per column.
pub type Row = Vec<i64>;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed.max(1))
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
        (self.next() >> 16) % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub(crate) fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}

/// Zipf(s): value k has weight 1/(k+1)^s, so value 0 is hot. Sampling inverts the CDF by binary search.
pub(crate) struct Zipf(Vec<f64>);
impl Zipf {
    pub(crate) fn new(n: usize, s: f64) -> Self {
        let w: Vec<f64> = (1..=n).map(|k| 1.0 / (k as f64).powf(s)).collect();
        let tot: f64 = w.iter().sum();
        let mut acc = 0.0;
        Zipf(
            w.iter()
                .map(|x| {
                    acc += x / tot;
                    acc
                })
                .collect(),
        )
    }
    pub(crate) fn sample(&self, r: &mut Rng) -> i64 {
        let u = r.unit();
        self.0.partition_point(|&c| c < u).min(self.0.len() - 1) as i64
    }
}
