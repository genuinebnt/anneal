//! Substring search, four ways.
//!
//! * [`find_naive`] tries every offset with a slice comparison.
//! * [`find_std`] is `str::find`, which uses the Two-Way algorithm.
//! * [`find_rare`] scans for the rarest byte of the needle with a vector compare and checks the whole needle only there. This is
//!   the idea behind the `memchr` crate's searcher.
//! * [`find_first_last`] compares the needle's first byte and its last byte across sixteen (SSE2), thirty-two (AVX2) or sixteen
//!   (NEON) offsets at once, ANDs the two answers, and checks the whole needle only where both agree. This is the "generic SIMD"
//!   search described by Wojciech Muła.
//!
//! Every version returns the first match, or `None`. The needle must be non-empty for the vector versions to be called; an
//! empty needle matches at offset 0 everywhere.

pub fn find_naive(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() {
        return Some(0);
    }
    h.windows(n.len()).position(|w| w == n)
}

pub fn find_std(h: &str, n: &str) -> Option<usize> {
    h.find(n)
}

/// How rare a byte is in English text and source code: higher is rarer. Letters are ranked by frequency, then digits and
/// punctuation, and bytes that are not ASCII text are rarest of all.
pub fn rarity(b: u8) -> u8 {
    const ORDER: &[u8] = b" etaoinsrhldcumfpgwybvkxjqz";
    let lower = b.to_ascii_lowercase();
    match ORDER.iter().position(|&c| c == lower) {
        Some(i) if b.is_ascii_lowercase() || b == b' ' => i as u8,
        Some(i) => 40 + i as u8, // an uppercase letter is rarer than its lowercase form
        None if b.is_ascii_digit() => 100,
        None if b.is_ascii_punctuation() => 120,
        None => 200,
    }
}

/// The offset in `n` of its rarest byte, the first one if several tie.
pub fn rare_offset(n: &[u8]) -> usize {
    let mut best = 0;
    for (i, &b) in n.iter().enumerate() {
        if rarity(b) > rarity(n[best]) {
            best = i;
        }
    }
    best
}

/// Search for the rarest byte of the needle, then check the whole needle around each hit.
pub fn find_rare(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() {
        return Some(0);
    }
    if n.len() > h.len() {
        return None;
    }
    let k = rare_offset(n);
    let rare = n[k];
    // A start offset `s` is possible only when `s + k` is a hit and the needle fits: s <= h.len() - n.len().
    let last_start = h.len() - n.len();
    let mut from = k;
    while from <= last_start + k {
        let at = from + find_byte(&h[from..=last_start + k], rare)?;
        let start = at - k;
        if &h[start..start + n.len()] == n {
            return Some(start);
        }
        from = at + 1;
    }
    None
}

/// The first offset of `b`, scanning with a vector compare where there is one.
pub fn find_byte(h: &[u8], b: u8) -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: SSE2 is part of the x86-64 baseline.
        return unsafe { x86::find_byte_sse2(h, b) };
    }
    #[allow(unreachable_code)]
    h.iter().position(|&x| x == b)
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "sse2")]
    pub fn find_byte_sse2(h: &[u8], b: u8) -> Option<usize> {
        let nv = _mm_set1_epi8(b as i8);
        let mut i = 0;
        while i + 16 <= h.len() {
            // SAFETY: bytes i..i+16 are inside `h`; `loadu` needs no alignment.
            let v = unsafe { _mm_loadu_si128(h.as_ptr().add(i) as *const __m128i) };
            let m = _mm_movemask_epi8(_mm_cmpeq_epi8(v, nv)) as u32;
            if m != 0 {
                return Some(i + m.trailing_zeros() as usize);
            }
            i += 16;
        }
        h[i..].iter().position(|&x| x == b).map(|p| i + p)
    }

    /// First-and-last search, 16 offsets per step. `n.len() >= 2`.
    #[target_feature(enable = "sse2")]
    pub fn first_last_sse2(h: &[u8], n: &[u8]) -> Option<usize> {
        let k = n.len();
        let (first, last) = (_mm_set1_epi8(n[0] as i8), _mm_set1_epi8(n[k - 1] as i8));
        let mut i = 0;
        // Both loads must stay inside `h`: the second reads bytes i+k-1 .. i+k+15.
        while i + k + 15 <= h.len() {
            // SAFETY: the loop condition keeps both 16-byte loads inside `h`.
            let (a, b) = unsafe { (_mm_loadu_si128(h.as_ptr().add(i) as *const __m128i), _mm_loadu_si128(h.as_ptr().add(i + k - 1) as *const __m128i)) };
            let mut m = _mm_movemask_epi8(_mm_and_si128(_mm_cmpeq_epi8(a, first), _mm_cmpeq_epi8(b, last))) as u32;
            while m != 0 {
                let at = i + m.trailing_zeros() as usize;
                if &h[at..at + k] == n {
                    return Some(at);
                }
                m &= m - 1;
            }
            i += 16;
        }
        super::find_naive(&h[i..], n).map(|p| i + p)
    }

    /// The same at 32 offsets per step.
    #[target_feature(enable = "avx2")]
    pub fn first_last_avx2(h: &[u8], n: &[u8]) -> Option<usize> {
        let k = n.len();
        let (first, last) = (_mm256_set1_epi8(n[0] as i8), _mm256_set1_epi8(n[k - 1] as i8));
        let mut i = 0;
        while i + k + 31 <= h.len() {
            // SAFETY: the loop condition keeps both 32-byte loads inside `h`.
            let (a, b) = unsafe { (_mm256_loadu_si256(h.as_ptr().add(i) as *const __m256i), _mm256_loadu_si256(h.as_ptr().add(i + k - 1) as *const __m256i)) };
            let mut m = _mm256_movemask_epi8(_mm256_and_si256(_mm256_cmpeq_epi8(a, first), _mm256_cmpeq_epi8(b, last))) as u32;
            while m != 0 {
                let at = i + m.trailing_zeros() as usize;
                if &h[at..at + k] == n {
                    return Some(at);
                }
                m &= m - 1;
            }
            i += 32;
        }
        super::find_naive(&h[i..], n).map(|p| i + p)
    }
}

#[cfg(target_arch = "aarch64")]
mod arm {
    use std::arch::aarch64::*;

    /// First-and-last search on NEON. The mask has four bits per byte (`vshrn`), so a hit is at `trailing_zeros() / 4`.
    #[target_feature(enable = "neon")]
    pub fn first_last_neon(h: &[u8], n: &[u8]) -> Option<usize> {
        let k = n.len();
        let (first, last) = (vdupq_n_u8(n[0]), vdupq_n_u8(n[k - 1]));
        let mut i = 0;
        while i + k + 15 <= h.len() {
            // SAFETY: the loop condition keeps both 16-byte loads inside `h`.
            let (a, b) = unsafe { (vld1q_u8(h.as_ptr().add(i)), vld1q_u8(h.as_ptr().add(i + k - 1))) };
            let both = vandq_u8(vceqq_u8(a, first), vceqq_u8(b, last));
            let mut m = vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(both))));
            while m != 0 {
                let at = i + (m.trailing_zeros() / 4) as usize;
                if &h[at..at + k] == n {
                    return Some(at);
                }
                m &= !(0xF_u64 << (m.trailing_zeros() & !3));
            }
            i += 16;
        }
        super::find_naive(&h[i..], n).map(|p| i + p)
    }
}

/// The widest first-and-last search this CPU supports.
pub fn find_first_last(h: &[u8], n: &[u8]) -> Option<usize> {
    match n.len() {
        0 => return Some(0),
        1 => return find_byte(h, n[0]),
        l if l > h.len() => return None,
        _ => {}
    }
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: each call follows the feature check for it; SSE2 is part of the baseline.
        return unsafe {
            if is_x86_feature_detected!("avx2") {
                x86::first_last_avx2(h, n)
            } else {
                x86::first_last_sse2(h, n)
            }
        };
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is part of every AArch64 CPU.
        return unsafe { arm::first_last_neon(h, n) };
    }
    #[allow(unreachable_code)]
    find_naive(h, n)
}

/// The 128-bit version on its own, so the table can show what the wider vector buys.
#[cfg(target_arch = "x86_64")]
pub fn find_first_last_128(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.len() < 2 || n.len() > h.len() {
        return find_naive(h, n);
    }
    // SAFETY: SSE2 is part of the x86-64 baseline.
    unsafe { x86::first_last_sse2(h, n) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    fn text(rng: &mut Rng, n: usize, alphabet: &[u8]) -> Vec<u8> {
        (0..n).map(|_| alphabet[rng.below(alphabet.len() as u64) as usize]).collect()
    }

    fn all_agree(h: &[u8], n: &[u8]) {
        let want = find_naive(h, n);
        assert_eq!(find_rare(h, n), want, "rare: {:?} in {:?}", String::from_utf8_lossy(n), String::from_utf8_lossy(h));
        assert_eq!(find_first_last(h, n), want, "first_last: {:?} in {:?}", String::from_utf8_lossy(n), String::from_utf8_lossy(h));
        #[cfg(target_arch = "x86_64")]
        assert_eq!(find_first_last_128(h, n), want, "128: {:?} in {:?}", String::from_utf8_lossy(n), String::from_utf8_lossy(h));
        if let (Ok(hs), Ok(ns)) = (std::str::from_utf8(h), std::str::from_utf8(n)) {
            assert_eq!(find_std(hs, ns), want, "std");
        }
    }

    #[test]
    fn empty_and_oversized_needles() {
        all_agree(b"", b"");
        all_agree(b"abc", b"");
        all_agree(b"", b"a");
        all_agree(b"ab", b"abc");
        all_agree(b"abc", b"abc");
    }

    #[test]
    fn every_haystack_length_needle_length_and_position_on_a_two_letter_alphabet() {
        // A two-letter alphabet makes the first and last bytes match often, so the verification step is exercised hard.
        let mut rng = Rng(11);
        for hl in 0..100 {
            let h = text(&mut rng, hl, b"ab");
            for nl in 1..=40 {
                let n = text(&mut rng, nl, b"ab");
                all_agree(&h, &n);
            }
        }
    }

    #[test]
    fn a_needle_planted_at_every_offset_is_found_there() {
        let mut rng = Rng(12);
        for hl in [31usize, 32, 33, 47, 48, 63, 64, 65, 100] {
            let base = text(&mut rng, hl, b"abcdef");
            for nl in [2usize, 3, 5, 9, 17, 31] {
                if nl > hl {
                    continue;
                }
                for at in 0..=(hl - nl) {
                    let mut h = base.clone();
                    let n: Vec<u8> = (0..nl).map(|i| b'A' + (i as u8 % 26)).collect(); // capitals never occur in `base`
                    h[at..at + nl].copy_from_slice(&n);
                    assert_eq!(find_first_last(&h, &n), Some(at), "hl={hl} nl={nl} at={at}");
                    assert_eq!(find_rare(&h, &n), Some(at));
                }
            }
        }
    }

    #[test]
    fn the_first_match_wins_when_there_are_several() {
        let h = b"xx needle yy needle zz needle";
        for f in [find_naive, find_rare, find_first_last] {
            assert_eq!(f(h, b"needle"), Some(3));
        }
    }

    #[test]
    fn random_english_like_text_agrees() {
        let mut rng = Rng(13);
        for _ in 0..300 {
            let len = 20 + rng.below(400) as usize;
            let h = text(&mut rng, len, b"the quick brown fox jumps over a lazy dog ");
            let start = rng.below(h.len() as u64 - 4) as usize;
            let len = 1 + rng.below(12) as usize;
            let n = h[start..(start + len).min(h.len())].to_vec();
            all_agree(&h, &n);
            let mut miss = n.clone();
            miss[0] = b'#';
            all_agree(&h, &miss);
        }
    }

    #[test]
    fn rarity_orders_bytes_as_documented() {
        assert!(rarity(b'z') > rarity(b'e'));
        assert!(rarity(b'Q') > rarity(b'q'));
        assert!(rarity(b'7') > rarity(b'Q'));
        assert!(rarity(0xFE) > rarity(b'~'));
        assert_eq!(rare_offset(b"the zoo"), 4);
    }
}
