//! Runtime filters: when a hash join builds its small side first, it knows exactly which keys exist there. It can hand that
//! knowledge to the scan of the big side, which then skips rows (and whole blocks) that cannot match before they reach the join.
//!
//! Two filters, from cheapest to most selective:
//! * `MinMax`: the range of build keys. Cuts whole blocks of the probe column using each block's own min and max (a zone map).
//! * `Bloom`: a blocked Bloom filter. A probe key is looked up with ONE memory access (one 64-bit block) and a few bit tests.
//!   It can say "maybe" for a key that is absent (a false positive), never "no" for a key that is present.

use std::collections::HashMap;

pub const BLOCK_ROWS: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MinMax {
    pub min: i32,
    pub max: i32,
}

impl MinMax {
    pub fn of(keys: &[i32]) -> Option<MinMax> {
        Some(MinMax { min: *keys.iter().min()?, max: *keys.iter().max()? })
    }
    pub fn overlaps(&self, lo: i32, hi: i32) -> bool {
        lo <= self.max && hi >= self.min
    }
}

fn mix(k: i32) -> u64 {
    // a 64-bit finaliser (splitmix64): every input bit affects every output bit
    let mut x = (k as u32 as u64).wrapping_add(0x9E3779B97F4A7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

/// A blocked Bloom filter with 64-bit blocks and 4 bits per key. Choosing the block takes the high half of the hash; the four
/// bit positions come from the low 24 bits.
pub struct Bloom {
    blocks: Vec<u64>,
}

impl Bloom {
    pub fn with_bits_per_key(n: usize, bits_per_key: usize) -> Bloom {
        let blocks = (n * bits_per_key).div_ceil(64).max(1);
        Bloom { blocks: vec![0; blocks] }
    }
    fn locate(&self, k: i32) -> (usize, u64) {
        let h = mix(k);
        let block = (((h >> 32) * self.blocks.len() as u64) >> 32) as usize; // multiply-shift: a block number without a modulo
        let m = (1u64 << (h & 63)) | (1u64 << ((h >> 6) & 63)) | (1u64 << ((h >> 12) & 63)) | (1u64 << ((h >> 18) & 63));
        (block, m)
    }
    pub fn insert(&mut self, k: i32) {
        let (b, m) = self.locate(k);
        self.blocks[b] |= m;
    }
    pub fn maybe_contains(&self, k: i32) -> bool {
        let (b, m) = self.locate(k);
        self.blocks[b] & m == m
    }
    pub fn size_bytes(&self) -> usize {
        self.blocks.len() * 8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// No runtime filter: probe the hash table with every row.
    None,
    /// Skip blocks outside the build side's key range.
    MinMax,
    /// MinMax, then a Bloom lookup per remaining row before the hash table.
    MinMaxBloom,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct JoinStats {
    pub rows_total: usize,
    pub blocks_skipped: usize,
    pub rows_read: usize,
    pub bloom_rejected: usize,
    pub hash_probes: usize,
    pub matches: usize,
}

/// Count the join matches of `probe` against `build` (an equi-join; each build key may repeat), returning the number of matches and
/// what the scan had to touch.
pub fn join_count(build: &[i32], probe: &[i32], mode: Mode, bits_per_key: usize) -> JoinStats {
    let mut table: HashMap<i32, u32> = HashMap::new();
    for k in build {
        *table.entry(*k).or_insert(0) += 1;
    }
    let mm = MinMax::of(build);
    let mut bloom = Bloom::with_bits_per_key(table.len(), bits_per_key);
    for k in table.keys() {
        bloom.insert(*k);
    }
    let mut st = JoinStats { rows_total: probe.len(), ..Default::default() };
    for block in probe.chunks(BLOCK_ROWS) {
        if mode != Mode::None {
            // A zone map: this block's own min and max, known without reading its rows (stored beside it in a real file).
            let (lo, hi) = (*block.iter().min().unwrap(), *block.iter().max().unwrap());
            match mm {
                Some(m) if m.overlaps(lo, hi) => {}
                _ => {
                    st.blocks_skipped += 1;
                    continue;
                }
            }
        }
        for k in block {
            st.rows_read += 1;
            if mode == Mode::MinMaxBloom && !bloom.maybe_contains(*k) {
                st.bloom_rejected += 1;
                continue;
            }
            st.hash_probes += 1;
            if let Some(n) = table.get(k) {
                st.matches += *n as usize;
            }
        }
    }
    st
}
