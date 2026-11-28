//! Small tools the ledger needs and std does not have: a seeded xorshift generator (so every run is repeatable),
//! CRC-32 for the file store's frames, and FNV-1a for command fingerprints and log fingerprints.

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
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
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

pub(crate) fn fnv(bytes: &[u8], mut h: u64) -> u64 {
    for &b in bytes {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let (mut a, mut b) = (Rng::new(5), Rng::new(5));
        let first: Vec<u64> = (0..8).map(|_| a.below(1000)).collect();
        assert_eq!(first, (0..8).map(|_| b.below(1000)).collect::<Vec<_>>());
        assert_ne!(
            first,
            (0..8).map(|_| Rng::new(6).below(1000)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn fnv_chains_so_order_matters() {
        let seed = 0xcbf2_9ce4_8422_2325;
        assert_ne!(fnv(b"ba", seed), fnv(b"ab", seed));
        assert_eq!(fnv(b"b", fnv(b"a", seed)), fnv(b"ab", seed));
    }
}
