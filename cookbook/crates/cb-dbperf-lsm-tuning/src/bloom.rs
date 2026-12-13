//! Bloom filter with double hashing: probe i sits at `h1 + i * h2`.

pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub struct Bloom {
    bits: Vec<u64>,
    nbits: u64,
    k: u32,
}

impl Bloom {
    /// `bits_per_key == 0` makes a filter that never rejects.
    pub fn new(keys: usize, bits_per_key: u32) -> Bloom {
        if bits_per_key == 0 {
            return Bloom { bits: vec![], nbits: 0, k: 0 };
        }
        let nbits = ((keys as u64 * bits_per_key as u64).max(64) + 63) / 64 * 64;
        let k = ((bits_per_key as f64 * 0.693).round() as u32).clamp(1, 16);
        Bloom { bits: vec![0; (nbits / 64) as usize], nbits, k }
    }
    pub fn insert(&mut self, key: u64) {
        if self.nbits == 0 {
            return;
        }
        let h = mix(key);
        let (h1, h2) = (h, (h >> 32) | 1);
        for i in 0..self.k as u64 {
            let b = h1.wrapping_add(i.wrapping_mul(h2)) % self.nbits;
            self.bits[(b / 64) as usize] |= 1 << (b % 64);
        }
    }
    pub fn may_contain(&self, key: u64) -> bool {
        if self.nbits == 0 {
            return true;
        }
        let h = mix(key);
        let (h1, h2) = (h, (h >> 32) | 1);
        (0..self.k as u64).all(|i| {
            let b = h1.wrapping_add(i.wrapping_mul(h2)) % self.nbits;
            self.bits[(b / 64) as usize] >> (b % 64) & 1 == 1
        })
    }
    pub fn bytes(&self) -> usize {
        self.bits.len() * 8
    }
}
