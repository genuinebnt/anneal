//! UTF-8 validation on top of `ascii_prefix`: the SIMD kernel skips ASCII runs, a scalar decoder checks the rest.

use crate::Kernels;
/// Length of the multi-byte sequence starting at `s[0]` (which is >= 0x80), or None when invalid (RFC 3629: no overlongs,
/// no surrogates D800..DFFF, nothing above U+10FFFF).
fn multibyte_len(s: &[u8]) -> Option<usize> {
    let cont = |i: usize, lo: u8, hi: u8| s.get(i).is_some_and(|&b| (lo..=hi).contains(&b));
    match s[0] {
        0xC2..=0xDF => cont(1, 0x80, 0xBF).then_some(2),
        0xE0 => (cont(1, 0xA0, 0xBF) && cont(2, 0x80, 0xBF)).then_some(3),
        0xE1..=0xEC | 0xEE..=0xEF => (cont(1, 0x80, 0xBF) && cont(2, 0x80, 0xBF)).then_some(3),
        0xED => (cont(1, 0x80, 0x9F) && cont(2, 0x80, 0xBF)).then_some(3),
        0xF0 => (cont(1, 0x90, 0xBF) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
        0xF1..=0xF3 => {
            (cont(1, 0x80, 0xBF) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4)
        }
        0xF4 => (cont(1, 0x80, 0x8F) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
        _ => None,
    }
}
/// ASCII runs are skipped 32-64 bytes at a time by the SIMD kernel; only non-ASCII bytes take the scalar decoder.
pub fn validate_utf8(k: &Kernels, s: &[u8]) -> bool {
    let mut i = 0;
    loop {
        i += (k.ascii_prefix)(&s[i..]);
        if i >= s.len() {
            return true;
        }
        match multibyte_len(&s[i..]) {
            Some(n) => i += n,
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multibyte_len_rejects_overlongs_surrogates_and_too_large_code_points() {
        assert_eq!(multibyte_len("\u{e9}".as_bytes()), Some(2));
        assert_eq!(multibyte_len("\u{20ac}".as_bytes()), Some(3));
        assert_eq!(multibyte_len("\u{10348}".as_bytes()), Some(4));
        assert_eq!(multibyte_len(&[0xC0, 0x80]), None); // overlong NUL
        assert_eq!(multibyte_len(&[0xED, 0xA0, 0x80]), None); // surrogate U+D800
        assert_eq!(multibyte_len(&[0xF4, 0x90, 0x80, 0x80]), None); // above U+10FFFF
        assert_eq!(multibyte_len(&[0xE2, 0x82]), None); // cut short
    }

    #[test]
    fn every_variant_validates_the_same_way() {
        let s = "ascii then caf\u{e9}, then a cut \u{20ac}".as_bytes();
        for k in crate::variants() {
            assert!(validate_utf8(&k, s), "{}", k.name);
            assert!(!validate_utf8(&k, &s[..s.len() - 1]), "{}", k.name);
        }
    }
}
