//! The bloom filter each table carries: about 10 bits and 4 probes per key, so a read can skip a table that
//! definitely lacks the key. A false negative is impossible by construction.

use crate::error::{KvError, Result};
use crate::record::{Entry, take, take_u32};

// ---------- bloom filter ----------
pub(crate) struct Bloom {
    bits: Vec<u8>,
    k: u8,
}

fn fnv1a(key: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in key {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (h >> 32) // extra mix: FNV's low bits are weak and we take a modulus
}

impl Bloom {
    /// ~10 bits per key with 4 probes gives about a 1-2% false-positive rate; false NEGATIVES are impossible by construction.
    pub(crate) fn build(entries: &[Entry]) -> Bloom {
        let nbytes = (entries.len() * 10).max(64).div_ceil(8);
        let mut bloom = Bloom {
            bits: vec![0; nbytes],
            k: 4,
        };
        for (key, _) in entries {
            for p in bloom.probes(key).collect::<Vec<_>>() {
                bloom.bits[p / 8] |= 1 << (p % 8);
            }
        }
        bloom
    }
    /// double hashing: probe_i = h1 + i*h2 simulates k independent hash functions from one 64-bit hash
    fn probes(&self, key: &[u8]) -> impl Iterator<Item = usize> + use<> {
        let nbits = (self.bits.len() * 8) as u64;
        let (h1, h2) = (fnv1a(key), fnv1a(key).rotate_left(31) | 1);
        (0..self.k as u64).map(move |i| (h1.wrapping_add(i.wrapping_mul(h2)) % nbits) as usize)
    }
    pub(crate) fn may_contain(&self, key: &[u8]) -> bool {
        self.probes(key)
            .all(|p| self.bits[p / 8] & (1 << (p % 8)) != 0)
    }
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.k);
        out.extend((self.bits.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.bits);
    }
    pub(crate) fn decode(buf: &[u8]) -> Result<Bloom> {
        let mut pos = 0;
        let k = take(buf, &mut pos, 1)?[0];
        let n = take_u32(buf, &mut pos)? as usize;
        let bits = take(buf, &mut pos, n)?.to_vec();
        if bits.is_empty() || k == 0 {
            return Err(KvError::Corrupt("empty bloom"));
        }
        Ok(Bloom { bits, k })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(n: usize) -> Vec<Entry> {
        (0..n)
            .map(|i| (format!("key{i}").into_bytes(), None))
            .collect()
    }

    #[test]
    fn every_stored_key_passes() {
        let bloom = Bloom::build(&entries(500));
        assert!((0..500).all(|i| bloom.may_contain(format!("key{i}").as_bytes())));
    }

    #[test]
    fn most_absent_keys_are_rejected() {
        let bloom = Bloom::build(&entries(1000));
        let fp = (0..10_000)
            .filter(|i| bloom.may_contain(format!("other{i}").as_bytes()))
            .count();
        assert!(fp < 500, "{fp} false positives in 10000");
    }

    #[test]
    fn the_filter_round_trips_and_an_empty_one_is_refused() {
        let bloom = Bloom::build(&entries(20));
        let mut buf = Vec::new();
        bloom.encode(&mut buf);
        let back = Bloom::decode(&buf).unwrap();
        assert_eq!((back.bits, back.k), (bloom.bits, bloom.k));
        assert!(matches!(
            Bloom::decode(&[4, 0, 0, 0, 0]),
            Err(KvError::Corrupt("empty bloom"))
        ));
    }
}
