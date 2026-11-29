//! The wire primitives. A message is a flat sequence of (tag, payload), where tag = varint(field_number << 3 |
//! wire_type). Varints, ZigZag, the five wire types, and `skip`, which steps over a field the reader does not know.
//! Every length is checked against the remaining input before anything is allocated, and group nesting is capped.

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum WireError {
    Truncated,
    VarintOverflow,
    BadFieldNumber,
    BadWireType,
    UnbalancedGroup,
    TooDeep,
    BadUtf8,
}
pub(crate) const VARINT: u8 = 0;
pub(crate) const I64: u8 = 1;
pub(crate) const LEN: u8 = 2;
const SGROUP: u8 = 3;
const EGROUP: u8 = 4;
pub(crate) const I32: u8 = 5;
pub(crate) const MAX_DEPTH: u32 = 100;
pub(crate) const MAX_FIELD: u64 = (1 << 29) - 1;

pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
pub fn get_varint(buf: &mut &[u8]) -> Result<u64, WireError> {
    let mut v = 0u64;
    for i in 0..10 {
        let (&b, rest) = buf.split_first().ok_or(WireError::Truncated)?;
        *buf = rest;
        // the 10th byte may only contribute the 64th bit
        if i == 9 && b > 1 {
            return Err(WireError::VarintOverflow);
        }
        v |= u64::from(b & 0x7f) << (7 * i);
        if b < 0x80 {
            return Ok(v);
        }
    }
    Err(WireError::VarintOverflow)
}
pub fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}
pub fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}
pub(crate) fn take<'a>(buf: &mut &'a [u8], n: u64) -> Result<&'a [u8], WireError> {
    if n > buf.len() as u64 {
        return Err(WireError::Truncated); // checked BEFORE anything is allocated
    }
    let (head, tail) = buf.split_at(n as usize);
    *buf = tail;
    Ok(head)
}
pub(crate) fn get_tag(buf: &mut &[u8]) -> Result<(u32, u8), WireError> {
    let tag = get_varint(buf)?;
    let (number, wire) = (tag >> 3, (tag & 7) as u8);
    if number == 0 || number > MAX_FIELD {
        return Err(WireError::BadFieldNumber);
    }
    if wire > I32 {
        return Err(WireError::BadWireType);
    }
    Ok((number as u32, wire))
}
pub(crate) fn put_tag(out: &mut Vec<u8>, number: u32, wire: u8) {
    put_varint(out, u64::from(number) << 3 | u64::from(wire));
}
/// Consume the payload of a record whose tag has been read.
pub(crate) fn skip(buf: &mut &[u8], number: u32, wire: u8, depth: u32) -> Result<(), WireError> {
    match wire {
        VARINT => drop(get_varint(buf)?),
        I64 => drop(take(buf, 8)?),
        I32 => drop(take(buf, 4)?),
        LEN => {
            let n = get_varint(buf)?;
            take(buf, n)?;
        }
        SGROUP => {
            if depth >= MAX_DEPTH {
                return Err(WireError::TooDeep);
            }
            loop {
                let (n, w) = get_tag(buf)?;
                if w == EGROUP {
                    return if n == number {
                        Ok(())
                    } else {
                        Err(WireError::UnbalancedGroup)
                    };
                }
                skip(buf, n, w, depth + 1)?;
            }
        }
        _ => return Err(WireError::UnbalancedGroup), // a stray EGROUP
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_take_seven_bits_per_byte() {
        for (v, len) in [
            (0u64, 1),
            (127, 1),
            (128, 2),
            (16_383, 2),
            (16_384, 3),
            (u64::MAX, 10),
        ] {
            let mut out = vec![];
            put_varint(&mut out, v);
            assert_eq!(out.len(), len, "{v}");
            assert_eq!(get_varint(&mut &out[..]), Ok(v));
        }
    }

    #[test]
    fn zigzag_keeps_small_negative_numbers_small() {
        assert_eq!([0, -1, 1, -2, 2].map(zigzag), [0, 1, 2, 3, 4]);
        assert_eq!(unzigzag(zigzag(i64::MIN)), i64::MIN);
    }

    #[test]
    fn a_length_past_the_end_is_an_error_before_any_allocation() {
        let mut buf: &[u8] = &[1, 2, 3];
        assert_eq!(take(&mut buf, u64::MAX), Err(WireError::Truncated));
        assert_eq!(take(&mut buf, 2), Ok(&[1u8, 2][..]));
        assert_eq!(buf, [3]);
    }
}
