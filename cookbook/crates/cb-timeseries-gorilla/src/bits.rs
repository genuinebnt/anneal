//! The bit stream every codec shares: a writer that appends single bits, most significant first, and a reader that
//! gives `None` when the input runs out (so truncation is an error, never a panic).

#[derive(Default)]
pub(crate) struct BitWriter {
    pub(crate) buf: Vec<u8>,
    pub(crate) nbits: usize,
}
impl BitWriter {
    pub(crate) fn bit(&mut self, b: bool) {
        if self.nbits.is_multiple_of(8) {
            self.buf.push(0);
        }
        if b {
            let last = self.buf.len() - 1;
            self.buf[last] |= 0x80 >> (self.nbits % 8);
        }
        self.nbits += 1;
    }
    /// Write the low `n` bits of `v`, most significant first. n in 0..=64.
    pub(crate) fn bits(&mut self, v: u64, n: u32) {
        debug_assert!(n <= 64);
        for i in (0..n).rev() {
            self.bit((v >> i) & 1 == 1);
        }
    }
}
pub(crate) struct BitReader<'a> {
    buf: &'a [u8],
    pub(crate) pos: usize,
}
impl<'a> BitReader<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        BitReader { buf, pos: 0 }
    }
    pub(crate) fn bit(&mut self) -> Option<bool> {
        let byte = *self.buf.get(self.pos / 8)?;
        let b = byte & (0x80 >> (self.pos % 8)) != 0;
        self.pos += 1;
        Some(b)
    }
    pub(crate) fn bits(&mut self, n: u32) -> Option<u64> {
        let mut v = 0u64;
        for _ in 0..n {
            v = (v << 1) | self.bit()? as u64;
        }
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bit_is_the_top_bit_of_the_first_byte() {
        let mut w = BitWriter::default();
        w.bit(true);
        w.bits(0b01, 2);
        assert_eq!(w.buf, [0b1010_0000]);
        assert_eq!(w.nbits, 3);
    }

    #[test]
    fn reading_past_the_end_is_none() {
        let mut r = BitReader::new(&[0xff]);
        assert_eq!(r.bits(8), Some(0xff));
        assert_eq!(r.bit(), None);
    }
}
