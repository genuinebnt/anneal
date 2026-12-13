//! Bytes on disk: zigzag varints, a bounds-checked read cursor, CRC-32 for the WAL frames, and the chunk format of
//! a block (delta-of-delta varint timestamps, byte-trimmed XOR values: Gorilla's idea, byte aligned).

pub(crate) const STALE: u64 = 0x7ff0_0000_0000_0002; // Prometheus's staleness NaN payload
pub(crate) fn is_stale(bits: u64) -> bool {
    bits == STALE
}
pub(crate) fn zigzag(x: i64) -> u64 {
    ((x << 1) ^ (x >> 63)) as u64
}
fn unzigzag(u: u64) -> i64 {
    ((u >> 1) as i64) ^ -((u & 1) as i64)
}
pub(crate) fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
pub(crate) fn put_str(out: &mut Vec<u8>, s: &str) {
    put_varint(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}
/// A read cursor over bytes. Every read is bounds-checked and returns `None` past the end.
pub(crate) struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
}
impl<'a> Cur<'a> {
    pub(crate) fn new(b: &'a [u8]) -> Cur<'a> {
        Cur { b, pos: 0 }
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    pub(crate) fn varint(&mut self) -> Option<u64> {
        let (mut v, mut shift) = (0u64, 0u32);
        loop {
            let byte = self.u8()?;
            v |= ((byte & 0x7f) as u64).checked_shl(shift)?;
            if byte & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }
    pub(crate) fn zz(&mut self) -> Option<i64> {
        self.varint().map(unzigzag)
    }
    pub(crate) fn u64le(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }
    pub(crate) fn string(&mut self) -> Option<String> {
        let n = self.varint()? as usize;
        String::from_utf8(self.bytes(n)?.to_vec()).ok()
    }
}
pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB88320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

// ---------------------------------------------------------------- chunk encoding (byte-aligned Gorilla-ish)
pub(crate) fn encode_chunk(pts: &[(i64, u64)]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, pts.len() as u64);
    let (mut prev_t, mut prev_d, mut prev_v) = (0i64, 0i64, 0u64);
    for (i, &(t, v)) in pts.iter().enumerate() {
        if i == 0 {
            put_varint(&mut out, zigzag(t));
            out.extend_from_slice(&v.to_le_bytes());
        } else {
            let d = t.wrapping_sub(prev_t);
            put_varint(&mut out, zigzag(d.wrapping_sub(prev_d)));
            prev_d = d;
            let x = v ^ prev_v;
            if x == 0 {
                out.push(0xFF);
            } else {
                let (lzb, tzb) = (x.leading_zeros() / 8, x.trailing_zeros() / 8);
                out.push((lzb << 4 | tzb) as u8);
                out.extend_from_slice(&(x >> (8 * tzb)).to_le_bytes()[..(8 - lzb - tzb) as usize]);
            }
        }
        prev_t = t;
        prev_v = v;
    }
    out
}
pub(crate) fn decode_chunk(b: &[u8]) -> Option<Vec<(i64, u64)>> {
    let mut c = Cur::new(b);
    let n = c.varint()? as usize;
    let mut out = Vec::with_capacity(n.min(1 << 16));
    let (mut t, mut d, mut v) = (0i64, 0i64, 0u64);
    for i in 0..n {
        if i == 0 {
            t = c.zz()?;
            v = c.u64le()?;
        } else {
            d = d.wrapping_add(c.zz()?);
            t = t.wrapping_add(d);
            let ctl = c.u8()?;
            if ctl != 0xFF {
                let (lzb, tzb) = ((ctl >> 4) as u32, (ctl & 15) as u32);
                if lzb + tzb > 7 {
                    return None;
                }
                let mut buf = [0u8; 8];
                buf[..(8 - lzb - tzb) as usize].copy_from_slice(c.bytes((8 - lzb - tzb) as usize)?);
                v ^= u64::from_le_bytes(buf) << (8 * tzb);
            }
        }
        out.push((t, v));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_and_zigzag_round_trip_at_the_extremes() {
        for x in [0, 1, -1, 63, -64, i64::MAX, i64::MIN] {
            let mut out = Vec::new();
            put_varint(&mut out, zigzag(x));
            assert_eq!(Cur::new(&out).zz(), Some(x));
        }
        assert!(zigzag(-1) < zigzag(100), "small negatives stay small");
    }

    #[test]
    fn an_overlong_varint_is_an_error_not_a_wrap() {
        assert_eq!(Cur::new(&[0x80; 11]).varint(), None);
        assert_eq!(Cur::new(&[0x80]).varint(), None, "truncated");
    }

    #[test]
    fn crc32_is_the_standard_ieee_checksum() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
