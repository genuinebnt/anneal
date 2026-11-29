//! The byte reader the decoder runs on, with LEB128 integers.
//!
//! LEB128 stores 7 bits per byte, and a set high bit means "another byte follows". The reader caps the byte count by
//! the integer's width and rejects a last byte with bits the width cannot hold, so a malformed integer is an error
//! with its offset, never a panic or a silent wrap. Vector lengths are checked against the bytes left before anything
//! is allocated, so a hostile length cannot make us allocate gigabytes.

use crate::types::{Error, Res, ValType};

pub(crate) struct Reader<'a> {
    pub(crate) b: &'a [u8], // already cut at the end of the enclosing section/body
    pub(crate) pos: usize,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `b`. The decoder builds sub-readers with `pos` set, so offsets stay absolute.
    pub(crate) fn new(b: &'a [u8]) -> Self {
        Reader { b, pos: 0 }
    }
    pub(crate) fn err<T>(&self, msg: impl Into<String>) -> Res<T> {
        Err(Error {
            offset: self.pos,
            msg: msg.into(),
        })
    }
    pub(crate) fn left(&self) -> usize {
        self.b.len() - self.pos
    }
    pub(crate) fn u8(&mut self) -> Res<u8> {
        match self.b.get(self.pos) {
            Some(&x) => {
                self.pos += 1;
                Ok(x)
            }
            None => self.err("unexpected end of input"),
        }
    }
    pub(crate) fn bytes(&mut self, n: usize) -> Res<&'a [u8]> {
        if n > self.left() {
            return self.err(format!("need {n} bytes, only {} left", self.left()));
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    /// Unsigned LEB128 of at most `bits` bits. Unused high bits of the last byte must be zero.
    pub(crate) fn leb_u(&mut self, bits: u32) -> Res<u64> {
        let mut result = 0u64;
        for k in 0..bits.div_ceil(7) {
            let shift = 7 * k;
            let b = self.u8()?;
            let low = (b & 0x7F) as u64;
            if shift + 7 > bits && (b & 0x80 != 0 || (low >> (bits - shift)) != 0) {
                return self.err("integer too large");
            }
            result |= low << shift;
            if b & 0x80 == 0 {
                return Ok(result);
            }
        }
        self.err("integer representation too long")
    }
    /// Signed LEB128: the unused bits of the last byte must replicate the sign bit.
    pub(crate) fn leb_s(&mut self, bits: u32) -> Res<i64> {
        let mut result = 0u64;
        for k in 0..bits.div_ceil(7) {
            let shift = 7 * k;
            let b = self.u8()?;
            let low = (b & 0x7F) as u64;
            result |= low << shift;
            if shift + 7 > bits {
                let rem = bits - shift;
                let high = low >> (rem - 1);
                let ones = (1u64 << (8 - rem)) - 1;
                if b & 0x80 != 0 || (high != 0 && high != ones) {
                    return self.err("integer too large");
                }
            }
            if b & 0x80 == 0 {
                if b & 0x40 != 0 && shift + 7 < 64 {
                    result |= u64::MAX << (shift + 7); // sign-extend
                }
                return Ok(result as i64);
            }
        }
        self.err("integer representation too long")
    }
    pub(crate) fn u32(&mut self) -> Res<u32> {
        Ok(self.leb_u(32)? as u32)
    }
    /// A vector length: every element takes at least one byte, so a longer claim is a lie.
    pub(crate) fn count(&mut self) -> Res<usize> {
        let n = self.u32()? as usize;
        if n > self.left() {
            return self.err("vector length exceeds remaining bytes");
        }
        Ok(n)
    }
    pub(crate) fn name(&mut self) -> Res<String> {
        let n = self.count()?;
        let raw = self.bytes(n)?.to_vec();
        String::from_utf8(raw).or_else(|_| self.err("invalid utf-8 name"))
    }
    pub(crate) fn valtype(&mut self) -> Res<ValType> {
        let b = self.u8()?;
        match ValType::from_byte(b) {
            Some(t) => Ok(t),
            None => Err(Error {
                offset: self.pos - 1,
                msg: format!("unsupported value type {b:#04x}"),
            }),
        }
    }
    pub(crate) fn limits(&mut self) -> Res<(u32, Option<u32>)> {
        let flag = self.u8()?;
        let min = self.u32()?;
        let max = match flag {
            0 => None,
            1 => Some(self.u32()?),
            _ => return self.err("bad limits flag"),
        };
        if max.is_some_and(|m| m < min) {
            return self.err("limits: max < min");
        }
        Ok((min, max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vector_length_longer_than_the_input_is_refused_before_allocating() {
        // a count of 1,000,000 (LEB128 C0 84 3D) with no bytes after it
        let e = Reader::new(&[0xC0, 0x84, 0x3D]).count().unwrap_err();
        assert_eq!(e.msg, "vector length exceeds remaining bytes");
        assert_eq!(e.offset, 3, "the offset points just past the count");
    }

    #[test]
    fn leb_u_is_capped_by_the_width_of_the_integer() {
        // 2^32 in five bytes: too wide for a u32, fine for a u64
        let b = [0x80, 0x80, 0x80, 0x80, 0x10];
        assert!(Reader::new(&b).leb_u(32).is_err());
        assert_eq!(Reader::new(&b).leb_u(64), Ok(1 << 32));
    }
}
