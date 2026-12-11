//! Four hash functions and how to judge them.
//!
//! * **Fx**: `(rotl(h, 5) ^ word) * K`. One multiply per word. Used by `rustc`. It is fast and has two properties to know: the
//!   *low* bits of the product depend only on the low bits of the input, and nothing is mixed back down from the high bits.
//! * **Fold** (a multiply-fold hash in the style of `ahash` and `foldhash`): multiply two 64-bit values to 128 bits and xor the
//!   halves. The high bits of the product reach the low bits, which is what Fx lacks.
//! * **FNV-1a**: one byte at a time, an xor and a multiply each. Simple, slow on long inputs.
//! * **SipHash-1-3**: what `std`'s default hasher is. Keyed, built to resist an attacker who picks the keys.
//!
//! Judging a hash: speed is one number. Quality is two. **Avalanche**: flip one input bit, and about half the output bits should
//! change; the table below gives the mean over all input bits. **Spread**: keys with a pattern (sequential, or multiples of a
//! power of two) should still fill buckets evenly when the bucket is chosen by masking the low bits.

use std::hash::{BuildHasherDefault, Hasher};

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

#[derive(Default, Clone, Copy)]
pub struct Fx(u64);

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(w));
        }
    }
    fn write_u64(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(FX_K);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FxBuild = BuildHasherDefault<Fx>;

/// A 128-bit multiply folded to 64 bits.
#[inline(always)]
pub fn fold(a: u64, b: u64) -> u64 {
    let p = (a as u128).wrapping_mul(b as u128);
    (p as u64) ^ ((p >> 64) as u64)
}

#[derive(Clone, Copy)]
pub struct Fold(u64);

impl Default for Fold {
    fn default() -> Self {
        Fold(0x243f_6a88_85a3_08d3)
    }
}

impl Hasher for Fold {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(w));
        }
        self.0 ^= bytes.len() as u64;
    }
    fn write_u64(&mut self, w: u64) {
        self.0 = fold(self.0 ^ w, 0x9e37_79b9_7f4a_7c15);
    }
    fn finish(&self) -> u64 {
        fold(self.0, 0xd6e8_feb8_6659_fd93)
    }
}

pub type FoldBuild = BuildHasherDefault<Fold>;

#[derive(Clone, Copy)]
pub struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FnvBuild = BuildHasherDefault<Fnv>;

/// The standard library's default hasher, SipHash-1-3 with a fixed zero key here so results repeat.
pub fn sip(bytes: &[u8]) -> u64 {
    #[allow(deprecated)]
    let mut h = std::hash::SipHasher::new();
    h.write(bytes);
    h.finish()
}

pub fn fx(bytes: &[u8]) -> u64 {
    let mut h = Fx::default();
    h.write(bytes);
    h.finish()
}

pub fn fold_hash(bytes: &[u8]) -> u64 {
    let mut h = Fold::default();
    h.write(bytes);
    h.finish()
}

pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h = Fnv::default();
    h.write(bytes);
    h.finish()
}

/// A finalizer that mixes every input bit into every output bit (splitmix64). Used by the tables.
#[inline(always)]
pub fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Mean fraction of output bits that change when one input bit of a `u64` key flips, over `samples` random keys and all 64 bits.
/// 0.5 is ideal. Also returns the worst single (input bit, output bit) fraction's distance from 0.5.
pub fn avalanche(h: impl Fn(u64) -> u64, samples: usize) -> (f64, f64) {
    let mut rng = perf_measure::rng::Rng(12345);
    let mut flips = vec![0u32; 64 * 64];
    for _ in 0..samples {
        let k = rng.next_u64();
        let base = h(k);
        for i in 0..64 {
            let d = base ^ h(k ^ (1 << i));
            for (o, f) in flips[i * 64..i * 64 + 64].iter_mut().enumerate() {
                *f += ((d >> o) & 1) as u32;
            }
        }
    }
    let total: u64 = flips.iter().map(|&f| f as u64).sum();
    let mean = total as f64 / (samples * 64 * 64) as f64;
    let worst = flips.iter().map(|&f| (f as f64 / samples as f64 - 0.5).abs()).fold(0.0, f64::max);
    (mean, worst)
}

/// Puts `n` keys `start + i * stride` into `1 << bits` buckets chosen by the low bits of the hash, and returns the size of the
/// fullest bucket. A fair spread gives about `n / buckets` plus a few.
pub fn fullest_bucket(h: impl Fn(u64) -> u64, n: u64, stride: u64, bits: u32) -> u64 {
    let mut counts = vec![0u64; 1 << bits];
    for i in 0..n {
        counts[(h(i * stride) as usize) & ((1 << bits) - 1)] += 1;
    }
    *counts.iter().max().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv_matches_the_published_vectors() {
        assert_eq!(fnv(b""), 0xcbf29ce484222325);
        assert_eq!(fnv(b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(fnv(b"foobar"), 0x85944171f73967e8);
    }

    #[test]
    fn hashes_are_deterministic_and_depend_on_every_byte() {
        for h in [fx as fn(&[u8]) -> u64, fold_hash, fnv, sip] {
            let a = [7u8; 40];
            assert_eq!(h(&a), h(&a));
            for i in 0..a.len() {
                let mut b = a;
                b[i] ^= 1;
                assert_ne!(h(&a), h(&b), "byte {i}");
            }
        }
    }

    #[test]
    fn length_is_part_of_the_hash_for_fold_and_sip() {
        assert_ne!(fold_hash(&[0u8; 8]), fold_hash(&[0u8; 16]));
        assert_ne!(sip(&[0u8; 8]), sip(&[0u8; 16]));
    }

    #[test]
    fn the_good_hashes_avalanche_and_fx_does_not() {
        let (m, w) = avalanche(mix64, 2000);
        assert!((m - 0.5).abs() < 0.01 && w < 0.06, "mix64 {m} {w}");
        let (m, w) = avalanche(|k| fold(k, 0x9e3779b97f4a7c15), 2000);
        assert!((m - 0.5).abs() < 0.05, "fold {m} {w}");
        let (m, w) = avalanche(|k| fx(&k.to_le_bytes()), 2000);
        // One multiply cannot move a high input bit into the low output bits: some pairs never flip.
        assert!(w > 0.45, "fx worst pair {w}");
        assert!(m < 0.45, "fx mean {m}");
    }

    #[test]
    fn multiples_of_a_power_of_two_all_land_in_one_fx_bucket() {
        let n = 10_000;
        let fx_full = fullest_bucket(|k| fx(&k.to_le_bytes()), n, 1 << 20, 10);
        let mix_full = fullest_bucket(mix64, n, 1 << 20, 10);
        assert_eq!(fx_full, n);
        assert!(mix_full < 40, "mix64 fullest {mix_full}");
    }

    #[test]
    fn sequential_keys_spread_evenly_under_fx() {
        let full = fullest_bucket(|k| fx(&k.to_le_bytes()), 100_000, 1, 10);
        assert!(full < 120, "fullest {full}");
    }
}
