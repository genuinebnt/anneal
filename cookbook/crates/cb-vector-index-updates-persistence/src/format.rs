//! The bytes on the "disk": a table-driven CRC-32 (IEEE), the typed `FormatError`, a bounds-checked little-endian
//! reader, and `check_crc`, which every parser calls before it trusts a single length field.

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();
pub(crate) fn crc32(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |c, &x| {
        CRC[((c ^ x as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

// ---------- byte reader / format errors ----------
/// Why a segment file or the manifest was rejected.
#[derive(Debug, PartialEq, Clone)]
pub(crate) enum FormatError {
    BadMagic,
    Version(u32),
    Truncated,
    Checksum { stored: u32, computed: u32 },
    Corrupt(&'static str),
}
/// A little-endian reader over a byte slice. Every read checks the bounds and fails with `Truncated`.
pub(crate) struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    /// Starts reading `b` at offset `p`.
    pub(crate) fn new(b: &'a [u8], p: usize) -> Rd<'a> {
        Rd { b, p }
    }
    /// The offset of the next unread byte.
    pub(crate) fn pos(&self) -> usize {
        self.p
    }
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], FormatError> {
        let end = self.p.checked_add(n).ok_or(FormatError::Truncated)?;
        let s = self.b.get(self.p..end).ok_or(FormatError::Truncated)?;
        self.p = end;
        Ok(s)
    }
    pub(crate) fn u16(&mut self) -> Result<u16, FormatError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub(crate) fn u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub(crate) fn u64(&mut self) -> Result<u64, FormatError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

/// Verifies the trailing crc32 and returns the covered body.
pub(crate) fn check_crc(bytes: &[u8]) -> Result<&[u8], FormatError> {
    if bytes.len() < 4 {
        return Err(FormatError::Truncated);
    }
    let (body, tail) = bytes.split_at(bytes.len() - 4);
    let stored = u32::from_le_bytes(tail.try_into().unwrap());
    let computed = crc32(body);
    if stored != computed {
        return Err(FormatError::Checksum { stored, computed });
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_ieee_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn check_crc_returns_the_body_and_rejects_any_flipped_bit() {
        let mut b = b"segment body".to_vec();
        let c = crc32(&b);
        b.extend_from_slice(&c.to_le_bytes());
        assert_eq!(check_crc(&b), Ok(&b"segment body"[..]));
        for bit in 0..b.len() * 8 {
            let mut bad = b.clone();
            bad[bit / 8] ^= 1 << (bit % 8);
            assert!(check_crc(&bad).is_err(), "flip of bit {bit} not caught");
        }
        assert_eq!(check_crc(b"abc"), Err(FormatError::Truncated));
    }

    #[test]
    fn the_reader_fails_with_truncated_instead_of_panicking() {
        let mut r = Rd::new(&[1, 0, 0, 0, 7], 0);
        assert_eq!(r.u32(), Ok(1));
        assert_eq!(r.pos(), 4);
        assert_eq!(r.u16(), Err(FormatError::Truncated));
        assert_eq!(r.take(usize::MAX), Err(FormatError::Truncated));
        assert_eq!(r.pos(), 4, "a failed read does not move the cursor");
    }
}
