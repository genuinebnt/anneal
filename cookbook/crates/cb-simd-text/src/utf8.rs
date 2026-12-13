//! UTF-8 validation, four ways.
//!
//! * [`validate_std`] is `std::str::from_utf8`: an ASCII fast path eight bytes at a time, then a branchy decoder.
//! * [`validate_branchy`] is the plain decoder most code writes: look at the lead byte, then check each continuation byte.
//! * [`validate_model`] is the idea behind the fast version, one byte at a time: classify every byte by looking at it and the
//!   byte before it in three 16-entry tables, and flag the result. It is slow, and every table entry can be read and tested.
//! * [`validate_simd`] is the same classification on sixteen bytes at once: SSSE3 `pshufb` on x86-64, NEON `tbl` on AArch64.
//!
//! The method is the one published by Keiser and Lemire ("Validating UTF-8 in less than one instruction per byte"). The
//! three-table form is the core of the algorithm; this version keeps it, drops the AVX2 and AVX-512 widths, and adds the
//! ASCII fast path that real inputs reward.

// One bit per kind of error. A byte pair is wrong when its three table entries share a set bit.
const TOO_SHORT: u8 = 1 << 0; // a lead byte (11xxxxxx) followed by something that is not a continuation
const TOO_LONG: u8 = 1 << 1; // an ASCII byte followed by a continuation (10xxxxxx)
const OVERLONG_3: u8 = 1 << 2; // E0 followed by 80..9F
const SURROGATE: u8 = 1 << 4; // ED followed by A0..BF
const OVERLONG_2: u8 = 1 << 5; // C0 or C1
const TWO_CONTS: u8 = 1 << 7; // two continuations in a row (valid only inside a 3 or 4 byte sequence; see `must23`)
const TOO_LARGE: u8 = 1 << 3; // F4 followed by 90..BF, or F5..FF
const TOO_LARGE_1000: u8 = 1 << 6; // F5..FF, or F4 followed by 90..BF
const OVERLONG_4: u8 = 1 << 6; // F0 followed by 80..8F
const CARRY: u8 = TOO_SHORT | TOO_LONG | TWO_CONTS;

/// Indexed by the high nibble of the previous byte.
pub const BYTE_1_HIGH: [u8; 16] = [
    TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, // 0x0_ to 0x7_: ASCII
    TWO_CONTS, TWO_CONTS, TWO_CONTS, TWO_CONTS, // 0x8_ to 0xB_: continuation bytes
    TOO_SHORT | OVERLONG_2, // 0xC_: a two-byte lead
    TOO_SHORT,              // 0xD_: a two-byte lead
    TOO_SHORT | OVERLONG_3 | SURROGATE, // 0xE_: a three-byte lead
    TOO_SHORT | TOO_LARGE | TOO_LARGE_1000 | OVERLONG_4, // 0xF_: a four-byte lead, or invalid
];
/// Indexed by the low nibble of the previous byte.
pub const BYTE_1_LOW: [u8; 16] = [
    CARRY | OVERLONG_3 | OVERLONG_2 | OVERLONG_4, // 0x_0: C0, E0, F0
    CARRY | OVERLONG_2,                           // 0x_1: C1
    CARRY,
    CARRY,
    CARRY | TOO_LARGE, // 0x_4: F4
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000 | SURROGATE, // 0x_D: ED
    CARRY | TOO_LARGE | TOO_LARGE_1000,
    CARRY | TOO_LARGE | TOO_LARGE_1000,
];
/// Indexed by the high nibble of the current byte.
pub const BYTE_2_HIGH: [u8; 16] = [
    TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, // ASCII after a lead byte
    TOO_LONG | OVERLONG_2 | TWO_CONTS | OVERLONG_3 | TOO_LARGE_1000 | OVERLONG_4, // 0x8_
    TOO_LONG | OVERLONG_2 | TWO_CONTS | OVERLONG_3 | TOO_LARGE,                  // 0x9_
    TOO_LONG | OVERLONG_2 | TWO_CONTS | SURROGATE | TOO_LARGE,                   // 0xA_
    TOO_LONG | OVERLONG_2 | TWO_CONTS | SURROGATE | TOO_LARGE,                   // 0xB_
    TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, // lead bytes after a lead byte
];

/// What the three tables say about the pair (`prev1`, `cur`). Zero means the pair is allowed.
#[inline]
pub fn classify(prev1: u8, cur: u8) -> u8 {
    BYTE_1_HIGH[(prev1 >> 4) as usize] & BYTE_1_LOW[(prev1 & 15) as usize] & BYTE_2_HIGH[(cur >> 4) as usize]
}

/// The pair table cannot see two bytes back. A byte that follows a 3-byte lead by two places, or a 4-byte lead by three, must
/// itself be a continuation, so `TWO_CONTS` (which the pair table raises for two continuations in a row) is *expected* there.
/// Returns 0x80 where that is so, and the caller XORs it in: expected and raised cancel, and anything else is an error.
#[inline]
pub fn must23(prev2: u8, prev3: u8) -> u8 {
    if prev2 >= 0xE0 || prev3 >= 0xF0 {
        0x80
    } else {
        0
    }
}

/// The model: the same tables, one byte at a time. A zero byte is appended so that a sequence cut short at the end shows up
/// as a lead byte followed by a non-continuation.
pub fn validate_model(s: &[u8]) -> bool {
    let at = |i: isize| if i < 0 { 0 } else { s.get(i as usize).copied().unwrap_or(0) };
    (0..=s.len() as isize).all(|i| classify(at(i - 1), at(i)) ^ must23(at(i - 2), at(i - 3)) == 0)
}

pub fn validate_std(s: &[u8]) -> bool {
    std::str::from_utf8(s).is_ok()
}

/// The decoder most code writes by hand: branch on the lead byte, check the continuation bytes.
pub fn validate_branchy(s: &[u8]) -> bool {
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b < 0x80 {
            i += 1;
            continue;
        }
        let cont = |j: usize, lo: u8, hi: u8| s.get(i + j).is_some_and(|&c| (lo..=hi).contains(&c));
        let n = match b {
            0xC2..=0xDF => cont(1, 0x80, 0xBF).then_some(2),
            0xE0 => (cont(1, 0xA0, 0xBF) && cont(2, 0x80, 0xBF)).then_some(3),
            0xE1..=0xEC | 0xEE | 0xEF => (cont(1, 0x80, 0xBF) && cont(2, 0x80, 0xBF)).then_some(3),
            0xED => (cont(1, 0x80, 0x9F) && cont(2, 0x80, 0xBF)).then_some(3),
            0xF0 => (cont(1, 0x90, 0xBF) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
            0xF1..=0xF3 => (cont(1, 0x80, 0xBF) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
            0xF4 => (cont(1, 0x80, 0x8F) && cont(2, 0x80, 0xBF) && cont(3, 0x80, 0xBF)).then_some(4),
            _ => None,
        };
        match n {
            Some(n) => i += n,
            None => return false,
        }
    }
    true
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::{BYTE_1_HIGH, BYTE_1_LOW, BYTE_2_HIGH};
    use std::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "ssse3")]
    fn table(t: &[u8; 16]) -> __m128i {
        // SAFETY: `t` is 16 readable bytes and `loadu` has no alignment requirement.
        unsafe { _mm_loadu_si128(t.as_ptr() as *const __m128i) }
    }

    /// The flags for the 16 bytes in `v`, given the 16 bytes before them in `prev`. Zero in every lane means valid so far.
    #[inline]
    #[target_feature(enable = "ssse3")]
    fn check(v: __m128i, prev: __m128i) -> __m128i {
        let low = _mm_set1_epi8(0x0F);
        let prev1 = _mm_alignr_epi8::<15>(v, prev);
        let prev2 = _mm_alignr_epi8::<14>(v, prev);
        let prev3 = _mm_alignr_epi8::<13>(v, prev);
        let hi1 = _mm_and_si128(_mm_srli_epi16::<4>(prev1), low);
        let lo1 = _mm_and_si128(prev1, low);
        let hi2 = _mm_and_si128(_mm_srli_epi16::<4>(v), low);
        let sc = _mm_and_si128(
            _mm_and_si128(_mm_shuffle_epi8(table(&BYTE_1_HIGH), hi1), _mm_shuffle_epi8(table(&BYTE_1_LOW), lo1)),
            _mm_shuffle_epi8(table(&BYTE_2_HIGH), hi2),
        );
        // prev2 >= 0xE0 or prev3 >= 0xF0: saturating-subtract so the top bit is set exactly then.
        let third = _mm_subs_epu8(prev2, _mm_set1_epi8(0x60));
        let fourth = _mm_subs_epu8(prev3, _mm_set1_epi8(0x70));
        let must23_80 = _mm_and_si128(_mm_or_si128(third, fourth), _mm_set1_epi8(-128));
        _mm_xor_si128(must23_80, sc)
    }

    /// Nonzero when the last bytes of `prev` start a sequence that the next block must finish.
    #[inline]
    #[target_feature(enable = "ssse3")]
    fn incomplete(prev: __m128i) -> __m128i {
        let max = _mm_setr_epi8(-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 0xEFu8 as i8, 0xDFu8 as i8, 0xBFu8 as i8);
        _mm_subs_epu8(prev, max)
    }

    #[target_feature(enable = "ssse3")]
    pub fn validate<const ASCII_PATH: bool>(s: &[u8]) -> bool {
        let (blocks, rest) = s.as_chunks::<16>();
        let mut prev = _mm_setzero_si128();
        let mut err = _mm_setzero_si128();
        for b in blocks {
            // SAFETY: `b` is a 16-byte array and `loadu` has no alignment requirement.
            let v = unsafe { _mm_loadu_si128(b.as_ptr() as *const __m128i) };
            if ASCII_PATH && _mm_movemask_epi8(v) == 0 {
                err = _mm_or_si128(err, incomplete(prev)); // an all-ASCII block is wrong only if it follows an unfinished sequence
            } else {
                err = _mm_or_si128(err, check(v, prev));
            }
            prev = v;
        }
        // The last block is the remaining bytes padded with zeros. A zero after a lead byte is the "cut short" error, and
        // when `rest` is empty the block of zeros still catches a sequence left unfinished by the last full block.
        let mut tail = [0u8; 16];
        tail[..rest.len()].copy_from_slice(rest);
        // SAFETY: `tail` is a 16-byte array.
        let v = unsafe { _mm_loadu_si128(tail.as_ptr() as *const __m128i) };
        err = _mm_or_si128(err, check(v, prev));
        _mm_movemask_epi8(_mm_cmpeq_epi8(err, _mm_setzero_si128())) == 0xFFFF
    }
}

#[cfg(target_arch = "aarch64")]
mod arm {
    use super::{BYTE_1_HIGH, BYTE_1_LOW, BYTE_2_HIGH};
    use std::arch::aarch64::*;

    #[inline]
    #[target_feature(enable = "neon")]
    fn table(t: &[u8; 16]) -> uint8x16_t {
        // SAFETY: `t` is 16 readable bytes.
        unsafe { vld1q_u8(t.as_ptr()) }
    }

    #[inline]
    #[target_feature(enable = "neon")]
    fn check(v: uint8x16_t, prev: uint8x16_t) -> uint8x16_t {
        let low = vdupq_n_u8(0x0F);
        let prev1 = vextq_u8::<15>(prev, v);
        let prev2 = vextq_u8::<14>(prev, v);
        let prev3 = vextq_u8::<13>(prev, v);
        let sc = vandq_u8(
            vandq_u8(vqtbl1q_u8(table(&BYTE_1_HIGH), vshrq_n_u8::<4>(prev1)), vqtbl1q_u8(table(&BYTE_1_LOW), vandq_u8(prev1, low))),
            vqtbl1q_u8(table(&BYTE_2_HIGH), vshrq_n_u8::<4>(v)),
        );
        let third = vqsubq_u8(prev2, vdupq_n_u8(0x60));
        let fourth = vqsubq_u8(prev3, vdupq_n_u8(0x70));
        let must23_80 = vandq_u8(vorrq_u8(third, fourth), vdupq_n_u8(0x80));
        veorq_u8(must23_80, sc)
    }

    #[inline]
    #[target_feature(enable = "neon")]
    fn incomplete(prev: uint8x16_t) -> uint8x16_t {
        const MAX: [u8; 16] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xEF, 0xDF, 0xBF];
        // SAFETY: `MAX` is 16 readable bytes.
        vqsubq_u8(prev, unsafe { vld1q_u8(MAX.as_ptr()) })
    }

    #[target_feature(enable = "neon")]
    pub fn validate<const ASCII_PATH: bool>(s: &[u8]) -> bool {
        let (blocks, rest) = s.as_chunks::<16>();
        let mut prev = vdupq_n_u8(0);
        let mut err = vdupq_n_u8(0);
        for b in blocks {
            // SAFETY: `b` is a 16-byte array.
            let v = unsafe { vld1q_u8(b.as_ptr()) };
            if ASCII_PATH && vmaxvq_u8(v) < 0x80 {
                err = vorrq_u8(err, incomplete(prev));
            } else {
                err = vorrq_u8(err, check(v, prev));
            }
            prev = v;
        }
        let mut tail = [0u8; 16];
        tail[..rest.len()].copy_from_slice(rest);
        // SAFETY: `tail` is a 16-byte array.
        let v = unsafe { vld1q_u8(tail.as_ptr()) };
        err = vorrq_u8(err, check(v, prev));
        vmaxvq_u8(err) == 0
    }
}

/// Is the vector validator available on this CPU?
pub fn simd_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("ssse3")
    }
    #[cfg(target_arch = "aarch64")]
    {
        true // NEON is part of every AArch64 CPU
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

/// The vector validator with the ASCII fast path, or the branchy decoder on a CPU without one.
pub fn validate_simd(s: &[u8]) -> bool {
    run::<true>(s)
}

/// The vector validator without the ASCII fast path: every block takes the full table path.
pub fn validate_simd_full(s: &[u8]) -> bool {
    run::<false>(s)
}

fn run<const ASCII_PATH: bool>(s: &[u8]) -> bool {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("ssse3") {
        // SAFETY: SSSE3 was detected on this CPU just above.
        return unsafe { x86::validate::<ASCII_PATH>(s) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is part of every AArch64 CPU.
        return unsafe { arm::validate::<ASCII_PATH>(s) };
    }
    #[allow(unreachable_code)]
    validate_branchy(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    fn all(s: &[u8]) -> [bool; 5] {
        [validate_std(s), validate_branchy(s), validate_model(s), validate_simd(s), validate_simd_full(s)]
    }
    fn agree(s: &[u8]) {
        let r = all(s);
        assert!(r.iter().all(|&x| x == r[0]), "{s:02x?}: std, branchy, model, simd, simd_full = {r:?}");
    }

    #[test]
    fn the_known_cases() {
        for (s, ok) in [
            (&b""[..], true),
            (b"plain ascii", true),
            ("caf\u{e9}".as_bytes(), true),
            ("\u{20ac}".as_bytes(), true),
            ("\u{10348}".as_bytes(), true),
            (&[0xC0, 0x80][..], false),         // overlong NUL
            (&[0xC1, 0xBF], false),             // overlong
            (&[0xE0, 0x80, 0x80], false),       // overlong 3
            (&[0xED, 0xA0, 0x80], false),       // surrogate
            (&[0xF0, 0x80, 0x80, 0x80], false), // overlong 4
            (&[0xF4, 0x90, 0x80, 0x80], false), // above U+10FFFF
            (&[0xF5, 0x80, 0x80, 0x80], false),
            (&[0x80], false), // lone continuation
            (&[0xE2, 0x82], false), // cut short
            (&[0xFF], false),
        ] {
            assert_eq!(validate_std(s), ok, "{s:02x?}");
            assert_eq!(all(s), [ok; 5], "{s:02x?}");
        }
    }

    #[test]
    fn every_one_and_two_byte_input_agrees_with_std() {
        for a in 0..=255u8 {
            agree(&[a]);
            for b in 0..=255u8 {
                agree(&[a, b]);
            }
        }
    }

    #[test]
    fn every_three_byte_input_agrees_with_std() {
        // 16.7 million inputs through the model and std only; the vector versions get the sampled sweeps below.
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for c in 0..=255u8 {
                    let s = [a, b, c];
                    assert_eq!(validate_model(&s), validate_std(&s), "{s:02x?}");
                }
            }
        }
    }

    #[test]
    fn four_byte_inputs_made_of_the_boundary_bytes_agree() {
        // Every byte where a rule changes, and one either side of each.
        let edges = [0x00, 0x41, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0, 0xC1, 0xC2, 0xDF, 0xE0, 0xE1, 0xEC, 0xED, 0xEE, 0xEF, 0xF0, 0xF1, 0xF3, 0xF4, 0xF5, 0xFF];
        for a in edges {
            for b in edges {
                for c in edges {
                    for d in edges {
                        agree(&[a, b, c, d]);
                    }
                }
            }
        }
    }

    #[test]
    fn a_sequence_split_across_every_block_boundary_agrees() {
        // The bad cases are a sequence cut by the end of a block, a sequence cut by the end of the input, and an ASCII
        // block that follows a lead byte. Slide each of them over every offset in two blocks.
        let seqs: [&[u8]; 11] = [
            "\u{e9}".as_bytes(),
            "\u{20ac}".as_bytes(),
            "\u{10348}".as_bytes(),
            "\u{800}".as_bytes(),     // E0, the lowest three-byte lead
            "\u{d7ff}".as_bytes(),    // ED, the lead just below the surrogates
            "\u{10000}".as_bytes(),   // F0, the lowest four-byte lead
            "\u{10ffff}".as_bytes(),  // F4, the highest
            &[0xE2, 0x82],
            &[0xF0, 0x9F],
            &[0xC3],
            &[0xE0, 0xA0],
        ];
        for seq in seqs {
            for pad in 0..40 {
                for tail in 0..20 {
                    let mut s = vec![b'a'; pad];
                    s.extend_from_slice(seq);
                    s.extend(std::iter::repeat_n(b'z', tail));
                    agree(&s);
                }
            }
        }
    }

    #[test]
    fn random_text_and_random_corruption_agree() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let alphabet = ["a", "Z", " ", "\u{e9}", "\u{3b1}", "\u{20ac}", "\u{4e2d}", "\u{1f600}", "\u{10348}"];
        for _ in 0..4000 {
            let n = rng.below(60) as usize;
            let mut s: Vec<u8> = (0..n).flat_map(|_| alphabet[rng.below(9) as usize].bytes().collect::<Vec<_>>()).collect();
            assert!(validate_simd(&s) && validate_simd_full(&s), "valid text must pass");
            if !s.is_empty() {
                let at = rng.below(s.len() as u64) as usize;
                s[at] = rng.next() as u8;
            }
            agree(&s);
        }
    }

    #[test]
    fn random_bytes_agree() {
        let mut rng = Rng(7);
        for _ in 0..20000 {
            let n = rng.below(70) as usize;
            let s: Vec<u8> = (0..n).map(|_| if rng.below(3) == 0 { rng.next() as u8 } else { 0x80 | (rng.next() as u8 & 0x3F) }).collect();
            agree(&s);
        }
    }

    #[test]
    fn the_tables_flag_nothing_between_two_ascii_bytes() {
        for a in 0..0x80u8 {
            for b in 0..0x80u8 {
                assert_eq!(classify(a, b), 0, "{a:#x} {b:#x}");
            }
        }
    }
}
