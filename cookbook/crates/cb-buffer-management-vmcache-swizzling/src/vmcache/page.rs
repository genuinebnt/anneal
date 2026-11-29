//! The vmcache page-state word and the test page contents.
//!
//! One 64-bit word per page: 8 bits of state | 56 bits of VERSION. States: 0 Unlocked, 1..=252 Shared(n readers),
//! 253 Locked, 254 Marked (clock candidate), 255 Evicted. A page holds its id, an update counter, 13 derived words and
//! a checksum, so a torn, stale or poisoned copy fails [`verify_page`].

/// Words per page.
pub(crate) const WORDS: usize = 16;
/// What an evicted page's memory reads as (`madvise(DONTNEED)`).
pub(crate) const POISON: u64 = 0xDEAD_DEAD_DEAD_DEAD;
/// The most readers a shared latch can count.
pub(crate) const MAX_SHARED: u64 = 252;
/// State: exclusively latched.
pub(crate) const LOCKED: u64 = 253;
/// State: a clock candidate, evicted on the next visit unless touched.
pub(crate) const MARKED: u64 = 254;
/// State: not resident.
pub(crate) const EVICTED: u64 = 255;

/// The 8-bit state of a page-state word.
pub(crate) fn state_of(w: u64) -> u64 {
    w >> 56
}
/// The 56-bit version of a page-state word.
pub(crate) fn version_of(w: u64) -> u64 {
    w & ((1 << 56) - 1)
}
/// A page-state word from a state and a version.
pub(crate) fn word(state: u64, version: u64) -> u64 {
    state << 56 | version
}

/// The contents of one page.
pub type PageData = [u64; WORDS];
/// FNV-1a over every word but the last (which stores it).
fn checksum(d: &PageData) -> u64 {
    d[..WORDS - 1].iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ x).wrapping_mul(0x100_0000_01b3)
    })
}
/// [pid, update counter, 13 words derived from both, checksum]
#[allow(clippy::needless_range_loop)] // `i` is also part of each derived word's value
pub(crate) fn make_page(pid: u64, counter: u64) -> PageData {
    let mut d = [0u64; WORDS];
    d[0] = pid;
    d[1] = counter;
    for i in 2..WORDS - 1 {
        d[i] = (pid ^ counter.rotate_left(i as u32)).wrapping_mul(0x9E37_79B9_7F4A_7C15 + i as u64);
    }
    d[WORDS - 1] = checksum(&d);
    d
}
/// Panics unless `d` is exactly what page `pid` holds at its counter; returns the counter.
pub fn verify_page(pid: u64, d: &PageData) -> u64 {
    assert_eq!(
        *d,
        make_page(pid, d[1]),
        "page {pid}: torn, stale-slot or poisoned content"
    );
    d[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_word_packs_state_and_version() {
        let w = word(LOCKED, 123_456);
        assert_eq!((state_of(w), version_of(w)), (LOCKED, 123_456));
        assert_eq!(state_of(word(EVICTED, (1 << 56) - 1)), EVICTED);
    }

    #[test]
    fn a_page_verifies_and_reports_its_counter() {
        assert_eq!(verify_page(9, &make_page(9, 41)), 41);
    }

    #[test]
    #[should_panic(expected = "torn, stale-slot or poisoned")]
    fn poisoned_memory_fails_verification() {
        verify_page(3, &[POISON; WORDS]);
    }
}
