//! Bit packing: zigzag (small signed numbers to small unsigned ones), a `BitWriter` that lets a value straddle two
//! u64 words so any width 0 to 64 works, and `Packed`, a fixed-width array with random access and a range scan that
//! never unpacks into a vector.

pub(crate) fn bits_needed(x: u64) -> u32 {
    64 - x.leading_zeros()
}
/// Zigzag maps small-magnitude signed numbers to small unsigned ones: 0,-1,1,-2 -> 0,1,2,3.
pub(crate) fn zigzag(x: i64) -> u64 {
    ((x << 1) ^ (x >> 63)) as u64
}
pub(crate) fn unzigzag(z: u64) -> i64 {
    ((z >> 1) as i64) ^ -((z & 1) as i64)
}

/// Appends `width`-bit values back to back; a value may straddle a word boundary.
#[derive(Default)]
struct BitWriter {
    words: Vec<u64>,
    cur: u64,
    nbits: u32,
}
impl BitWriter {
    fn write(&mut self, v: u64, width: u32) {
        if width == 0 {
            return;
        }
        debug_assert!(width == 64 || v >> width == 0);
        if self.nbits < 64 {
            self.cur |= v << self.nbits;
        }
        let total = self.nbits + width;
        if total >= 64 {
            self.words.push(self.cur);
            // The bits that did not fit start the next word (nothing spilled if we were word aligned).
            self.cur = if self.nbits == 0 {
                0
            } else {
                v >> (64 - self.nbits)
            };
            self.nbits = total - 64;
        } else {
            self.nbits = total;
        }
    }
    fn finish(mut self) -> Vec<u64> {
        if self.nbits > 0 {
            self.words.push(self.cur);
        }
        self.words
    }
}

/// Fixed-width bit-packed integer array with random access.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Packed {
    words: Vec<u64>,
    pub(crate) width: u32,
    pub(crate) len: usize,
}
impl Packed {
    pub(crate) fn pack(vals: &[u64]) -> Self {
        let width = bits_needed(vals.iter().copied().max().unwrap_or(0));
        let mut w = BitWriter::default();
        vals.iter().for_each(|&v| w.write(v, width));
        Packed {
            words: w.finish(),
            width,
            len: vals.len(),
        }
    }
    pub(crate) fn get(&self, i: usize) -> u64 {
        if self.width == 0 {
            return 0;
        }
        let pos = i * self.width as usize;
        let (word, off) = (pos / 64, (pos % 64) as u32);
        let mut v = self.words[word] >> off;
        if off + self.width > 64 {
            v |= self.words[word + 1] << (64 - off);
        }
        if self.width == 64 {
            v
        } else {
            v & ((1u64 << self.width) - 1)
        }
    }
    pub(crate) fn bytes(&self) -> usize {
        self.words.len() * 8 + 1 // +1: the width byte
    }
    /// Selection-vector scan: row ids whose packed value is in `lo..=hi`, evaluated on the packed form.
    pub(crate) fn scan_range(&self, lo: u64, hi: u64, base: u32, out: &mut Vec<u32>) {
        for i in 0..self.len {
            let v = self.get(i);
            if lo <= v && v <= hi {
                out.push(base + i as u32);
            }
        }
    }
}
pub(crate) fn packed_bytes(items: usize, width: u32) -> usize {
    (items * width as usize).div_ceil(64) * 8 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigzag_maps_small_magnitudes_to_small_codes() {
        assert_eq!([0, -1, 1, -2, 2].map(zigzag), [0, 1, 2, 3, 4]);
        assert_eq!(unzigzag(zigzag(i64::MIN)), i64::MIN);
    }

    #[test]
    fn a_value_may_straddle_two_words() {
        let vals: Vec<u64> = (0..50).map(|i| (i * 7919) % 8192).collect(); // 13 bits: 64 is not a multiple
        let p = Packed::pack(&vals);
        assert_eq!(p.width, 13);
        assert!((0..vals.len()).all(|i| p.get(i) == vals[i]));
        assert_eq!(p.bytes(), packed_bytes(50, 13));
    }

    #[test]
    fn width_zero_stores_nothing() {
        let p = Packed::pack(&[0; 1000]);
        assert_eq!((p.width, p.words.len(), p.get(999)), (0, 0, 0));
    }
}
