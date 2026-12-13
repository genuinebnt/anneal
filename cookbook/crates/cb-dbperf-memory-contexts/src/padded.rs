//! Strings with spare bytes after the last one, so a copy may move 16 bytes at a time and not care where a string ends.
//! A string of 7 bytes is then one 16-byte load and one 16-byte store (a single NEON or SSE register each way), with no
//! call to `memcpy` and no tail loop. The price is the padding, on both sides: the source must be readable past its last
//! string and the destination writable past the last byte appended.

/// Bytes that must be valid after the last byte of a string for `append_overcopy`.
pub const PAD: usize = 16;

pub struct Padded {
    /// The strings back to back, then `PAD` zero bytes.
    bytes: Vec<u8>,
    ends: Vec<u32>,
}

impl Padded {
    pub fn new(items: &[&[u8]]) -> Padded {
        let total: usize = items.iter().map(|s| s.len()).sum();
        let mut bytes = Vec::with_capacity(total + PAD);
        let mut ends = Vec::with_capacity(items.len());
        for s in items {
            bytes.extend_from_slice(s);
            ends.push(u32::try_from(bytes.len()).expect("under 4 GiB"));
        }
        bytes.resize(total + PAD, 0);
        Padded { bytes, ends }
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    fn range(&self, i: usize) -> (usize, usize) {
        let from = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        (from, self.ends[i] as usize)
    }

    pub fn get(&self, i: usize) -> &[u8] {
        let (from, to) = self.range(i);
        &self.bytes[from..to]
    }

    /// Append string `i` to `out` with an exact copy.
    #[inline]
    pub fn append_exact(&self, i: usize, out: &mut Vec<u8>) {
        out.extend_from_slice(self.get(i));
    }

    /// Append string `i` to `out` in 16-byte steps. Bytes past the string are read from the source and written into the
    /// spare capacity of `out`, and only the string's own length is added to `out`.
    #[inline]
    pub fn append_overcopy(&self, i: usize, out: &mut Vec<u8>) {
        let (from, to) = self.range(i);
        let len = to - from;
        out.reserve(len + PAD);
        // SAFETY: `range` gives `from <= to <= total`, and `bytes` holds `total + PAD`. Each step starts at `at < len`, so
        // it reads up to `from + at + 16 < to + 16 <= total + PAD`, inside `bytes`, and writes up to
        // `out.len() + at + 16 < out.len() + len + 16`, inside the capacity just reserved. The two buffers are different
        // allocations (`out` is borrowed mutably, `self` shared). The first `len` bytes written are initialised.
        unsafe {
            let src = self.bytes.as_ptr().add(from);
            let dst = out.as_mut_ptr().add(out.len());
            let mut at = 0;
            while at < len {
                std::ptr::copy_nonoverlapping(src.add(at), dst.add(at), PAD);
                at += PAD;
            }
            out.set_len(out.len() + len);
        }
    }
}
