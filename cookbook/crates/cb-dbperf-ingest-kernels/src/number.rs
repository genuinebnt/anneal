//! Parsing decimal integers: one digit at a time, and eight digits per step with SWAR (SIMD within a register).

/// Value of eight ASCII digits held little endian in a u64 (the first digit in the low byte), or None if any byte is not a digit.
#[inline]
pub fn eight_digits(v: u64) -> Option<u64> {
    let ok = (v & 0xF0F0_F0F0_F0F0_F0F0) == 0x3030_3030_3030_3030 && (v.wrapping_add(0x0606_0606_0606_0606) & 0xF0F0_F0F0_F0F0_F0F0) == 0x3030_3030_3030_3030;
    if !ok {
        return None;
    }
    let mut x = v & 0x0F0F_0F0F_0F0F_0F0F;
    x = (x.wrapping_mul(2561)) >> 8;
    x = ((x & 0x00FF_00FF_00FF_00FF).wrapping_mul(6_553_601)) >> 16;
    x = ((x & 0x0000_FFFF_0000_FFFF).wrapping_mul(42_949_672_960_001)) >> 32;
    Some(x)
}

/// A non-negative integer: any number of leading zeros, then up to 19 digits (which always fit a `u64`). No sign, no spaces.
pub fn swar_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    // leading zeros carry no value; after them 19 digits always fit a u64
    let z = s.iter().take_while(|&&b| b == b'0').count();
    let s = if z == s.len() { return Some(0) } else { &s[z..] };
    if s.len() > 19 {
        return None;
    }
    let mut buf = [b'0'; 24];
    buf[24 - s.len()..].copy_from_slice(s);
    let a = eight_digits(u64::from_le_bytes(buf[0..8].try_into().unwrap()))?;
    let b = eight_digits(u64::from_le_bytes(buf[8..16].try_into().unwrap()))?;
    let c = eight_digits(u64::from_le_bytes(buf[16..24].try_into().unwrap()))?;
    // a holds digits 0..8 of 24, which are always zero for len <= 19 except the top three of a 19-digit number
    Some(a.wrapping_mul(10_000_000_000_000_000).wrapping_add(b * 100_000_000).wrapping_add(c))
}

/// Signed decimal with an optional leading `-` or `+`; None on anything else or on overflow.
pub fn swar_i64(s: &[u8]) -> Option<i64> {
    let (neg, digits) = match s.first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let v = swar_u64(digits)?;
    if neg {
        if v > i64::MAX as u64 + 1 {
            None
        } else {
            Some((v as i64).wrapping_neg())
        }
    } else if v > i64::MAX as u64 {
        None
    } else {
        Some(v as i64)
    }
}

/// One byte at a time, with the same contract as `swar_i64`.
pub fn scalar_i64(s: &[u8]) -> Option<i64> {
    let (neg, digits) = match s.first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i128 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (d - b'0') as i128;
        if v > i64::MAX as i128 + 1 {
            return None;
        }
    }
    let v = if neg { -v } else { v };
    i64::try_from(v).ok()
}
