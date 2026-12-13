//! The seeded generator, random record sizes (mostly small, a few far over a page), and the digest that compares two
//! runs.

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    pub(crate) fn var_bytes(&mut self, lo: usize, span: usize) -> Vec<u8> {
        let n = lo + self.below(span);
        self.bytes(n)
    }
    pub(crate) fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }
}

pub(crate) fn gen_data(rng: &mut Rng) -> Vec<u8> {
    let r = rng.below(100);
    let len = match r {
        0..=69 => rng.below(60),
        70..=92 => 60 + rng.below(100),
        93..=98 => rng.below(400),
        _ => 400 + rng.below(1500),
    };
    rng.bytes(len)
}

pub(crate) fn digest(h: u64, x: &[u8]) -> u64 {
    x.iter()
        .fold(h, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
