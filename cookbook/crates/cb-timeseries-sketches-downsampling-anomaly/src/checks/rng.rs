//! The seeded random number generator every check draws from (xorshift64*, with Box-Muller for Gaussians).

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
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
    pub(crate) fn f64(&mut self) -> f64 {
        ((self.next() >> 11) as f64 + 1.0) / ((1u64 << 53) as f64 + 1.0) // (0, 1)
    }
    pub(crate) fn gauss(&mut self) -> f64 {
        (-2.0 * self.f64().ln()).sqrt() * (2.0 * std::f64::consts::PI * self.f64()).cos() // Box-Muller
    }
    pub(crate) fn chance(&mut self, p: f64) -> bool {
        self.f64() < p
    }
}
