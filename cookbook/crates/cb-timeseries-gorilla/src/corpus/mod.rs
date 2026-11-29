//! The workloads: a small seeded generator and eleven kinds of series, from perfectly regular to random bits, special
//! floats, i64 extremes and unsorted timestamps.

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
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
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        (0..12).map(|_| self.f64()).sum::<f64>() - 6.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Regular,
    Jittery,
    Bursty,
    Constant,
    RandomWalk,
    Decimals,
    Counter,
    RandomBits,
    Special,
    Extremes,
    Unsorted,
}
pub(crate) const KINDS: [Kind; 11] = [
    Kind::Regular,
    Kind::Jittery,
    Kind::Bursty,
    Kind::Constant,
    Kind::RandomWalk,
    Kind::Decimals,
    Kind::Counter,
    Kind::RandomBits,
    Kind::Special,
    Kind::Extremes,
    Kind::Unsorted,
];
const SPECIALS: [f64; 12] = [
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    -0.0,
    0.0,
    f64::MIN_POSITIVE,
    5e-324,
    f64::MAX,
    f64::MIN,
    f64::EPSILON,
    1.0,
    -1.0,
];

pub(crate) fn gen_series(kind: Kind, n: usize, rng: &mut Rng) -> (Vec<i64>, Vec<f64>) {
    let t0 = 1_700_000_000_000 + rng.range(0, 1_000_000);
    let step = [1000, 10_000, 15_000, 60_000][rng.below(4) as usize];
    let ts: Vec<i64> = match kind {
        Kind::Jittery => (0..n as i64)
            .map(|i| t0 + i * step + rng.range(-20, 20))
            .collect(),
        Kind::Bursty => {
            let mut t = t0;
            (0..n)
                .map(|_| {
                    t += if rng.below(10) == 0 {
                        rng.range(1, 3_600_000)
                    } else {
                        rng.range(1, 5)
                    };
                    t
                })
                .collect()
        }
        Kind::Extremes => {
            let pool = [i64::MIN, i64::MAX, 0, 1, -1, i64::MIN + 1, i64::MAX - 1];
            (0..n)
                .map(|_| pool[rng.below(pool.len() as u64) as usize])
                .collect()
        }
        Kind::Unsorted => (0..n).map(|_| t0 + rng.range(-100_000, 100_000)).collect(),
        _ => (0..n as i64).map(|i| t0 + i * step).collect(),
    };
    let mut walk = 20.0 + rng.f64() * 10.0;
    let mut counter = 0u64;
    #[allow(clippy::approx_constant)]
    // just a base value: the exact digits fix the data the table was measured on
    let base = 3.14159 * (1 + rng.below(100)) as f64;
    let vals: Vec<f64> = (0..n)
        .map(|_| match kind {
            Kind::Constant => base,
            Kind::RandomWalk => {
                walk += rng.gauss() * 0.3;
                walk
            }
            Kind::Decimals => {
                walk += rng.gauss() * 0.5;
                (walk * 10.0).round() / 10.0
            }
            Kind::Counter => {
                counter += rng.below(50);
                counter as f64
            }
            Kind::RandomBits => f64::from_bits(rng.next()),
            Kind::Special => {
                if rng.below(3) == 0 {
                    SPECIALS[rng.below(SPECIALS.len() as u64) as usize]
                } else {
                    walk + rng.f64()
                }
            }
            _ => 100.0 + (rng.below(5) as f64) * 0.5,
        })
        .collect();
    (ts, vals)
}
