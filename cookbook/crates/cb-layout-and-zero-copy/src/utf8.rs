//! Checking that bytes are UTF-8, three ways, and a slow reference that says which answers are right.
//!
//! `std::str::from_utf8` already has a fast path for ASCII, and a long data-validation loop inside it. So the question
//! here is not how to beat it but how much each shortcut buys and costs: an ASCII check first, skipping the check with
//! `from_utf8_unchecked`, and a hand-written byte-at-a-time validator that is correct by construction and slow.

/// A byte-at-a-time validator written straight from the UTF-8 rules (RFC 3629): the lead byte sets the length, the
/// continuation bytes are `10xxxxxx`, overlong forms are rejected, surrogates (U+D800..U+DFFF) are rejected, and nothing
/// above U+10FFFF is allowed. It is the oracle for the tests.
pub fn validate_naive(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let (len, min, init) = match c {
            0x00..=0x7f => (1, 0, c as u32),
            0xc0..=0xdf => (2, 0x80, (c & 0x1f) as u32),
            0xe0..=0xef => (3, 0x800, (c & 0x0f) as u32),
            0xf0..=0xf7 => (4, 0x10000, (c & 0x07) as u32),
            _ => return false,
        };
        if i + len > b.len() {
            return false;
        }
        let mut cp = init;
        for k in 1..len {
            let cc = b[i + k];
            if cc & 0xc0 != 0x80 {
                return false;
            }
            cp = (cp << 6) | (cc & 0x3f) as u32;
        }
        if cp < min || cp > 0x10ffff || (0xd800..=0xdfff).contains(&cp) {
            return false;
        }
        i += len;
    }
    true
}

/// The standard library's validator.
pub fn std_check(b: &[u8]) -> bool {
    std::str::from_utf8(b).is_ok()
}

/// Checks for ASCII first, which is one pass of word-sized comparisons, and returns early if the whole input is ASCII.
/// Otherwise it validates with the standard library, which repeats the ASCII scan on the prefix.
pub fn ascii_first(b: &[u8]) -> bool {
    b.is_ascii() || std::str::from_utf8(b).is_ok()
}

/// Takes the claim on trust. Always `true` here so the timing includes only the call; the function exists to show what the
/// check costs by leaving it out. Using `from_utf8_unchecked` on data that is not UTF-8 is undefined behaviour.
pub fn trust(b: &[u8]) -> bool {
    // SAFETY: only used as a timing baseline on input that the caller built to be valid. The result is not used to
    // create a `&str`; this function builds one and reads its length so the call is not removed.
    let s = unsafe { std::str::from_utf8_unchecked(b) };
    !s.is_empty() || b.is_empty()
}

/// `n` bytes of ASCII text.
pub fn ascii_text(n: usize, seed: u64) -> Vec<u8> {
    let mut r = perf_measure::rng::Rng(seed);
    (0..n).map(|_| 0x20 + (r.next_u64() % 95) as u8).collect()
}

/// About `n` bytes of valid UTF-8 that mixes 1, 2, 3 and 4-byte characters.
pub fn mixed_text(n: usize, seed: u64) -> Vec<u8> {
    let mut r = perf_measure::rng::Rng(seed);
    let mut s = String::new();
    while s.len() < n {
        let c = match r.below(4) {
            0 => char::from_u32(0x20 + r.below(95) as u32).unwrap(),
            1 => char::from_u32(0xa0 + r.below(0x700) as u32).unwrap(),
            2 => char::from_u32(0x800 + r.below(0xd000) as u32).unwrap(),
            _ => char::from_u32(0x10000 + r.below(0x10000) as u32).unwrap(),
        };
        s.push(c);
    }
    s.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use perf_measure::rng::Rng;

    #[test]
    fn the_naive_validator_agrees_with_std_on_every_boundary_case() {
        let cases: &[&[u8]] = &[
            b"", b"abc", "é".as_bytes(), "€".as_bytes(), "😀".as_bytes(),
            &[0xc0, 0x80],             // overlong NUL
            &[0xc1, 0xbf],             // overlong
            &[0xe0, 0x80, 0x80],       // overlong three-byte
            &[0xf0, 0x80, 0x80, 0x80], // overlong four-byte
            &[0xed, 0xa0, 0x80],       // surrogate U+D800
            &[0xed, 0x9f, 0xbf],       // U+D7FF, valid
            &[0xee, 0x80, 0x80],       // U+E000, valid
            &[0xf4, 0x90, 0x80, 0x80], // U+110000, too large
            &[0xf4, 0x8f, 0xbf, 0xbf], // U+10FFFF, valid
            &[0xf5, 0x80, 0x80, 0x80], // lead byte too large
            &[0x80],                   // lone continuation
            &[0xc2],                   // truncated
            &[0xe2, 0x82],             // truncated
            &[0xff],
        ];
        for c in cases {
            assert_eq!(validate_naive(c), std_check(c), "{c:x?}");
        }
    }

    #[test]
    fn the_validators_agree_on_random_bytes_and_on_damaged_text() {
        let mut r = Rng(7);
        for _ in 0..20_000 {
            let n = r.below(12) as usize;
            let b: Vec<u8> = (0..n).map(|_| r.next_u64() as u8).collect();
            assert_eq!(validate_naive(&b), std_check(&b), "{b:x?}");
            assert_eq!(ascii_first(&b), std_check(&b), "{b:x?}");
        }
        let text = mixed_text(2000, 3);
        assert!(validate_naive(&text) && std_check(&text) && ascii_first(&text));
        for _ in 0..2000 {
            let mut t = text.clone();
            let i = r.below(t.len() as u64) as usize;
            t[i] = r.next_u64() as u8;
            assert_eq!(validate_naive(&t), std_check(&t), "byte {i}");
        }
    }

    #[test]
    fn the_generators_make_what_they_say() {
        assert!(ascii_text(1000, 1).is_ascii());
        let m = mixed_text(1000, 1);
        assert!(m.len() >= 1000 && !m.is_ascii() && std_check(&m));
        assert!(trust(&m) && trust(&[]));
    }
}
