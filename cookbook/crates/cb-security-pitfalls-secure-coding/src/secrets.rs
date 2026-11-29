//! Secrets. A comparison that stops at the first different byte leaks how far a guess got; the fix does the same work
//! for every input of a length. Tokens from a seeded generator can be predicted; tokens from the operating system cannot.

use std::io::Read;

use crate::rng::Rng;

// ---- 12. timing side channel
/// Returns (equal, bytes compared): the second value stands for elapsed time.
pub(crate) fn vuln_eq(a: &[u8], b: &[u8]) -> (bool, usize) {
    if a.len() != b.len() {
        return (false, 0);
    }
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => (false, i + 1),
        None => (true, a.len()),
    }
}
/// Same work for every input of a given length. The length itself is public.
pub(crate) fn fixed_eq(a: &[u8], b: &[u8]) -> (bool, usize) {
    if a.len() != b.len() {
        return (false, 0);
    }
    let difference = a
        .iter()
        .zip(b)
        .fold(0u8, |acc, (x, y)| std::hint::black_box(acc | (x ^ y)));
    (difference == 0, a.len())
}

// ---- 13. predictable tokens
/// A fine simulation RNG and a terrible token generator: seeded with the time, and invertible.
pub(crate) fn vuln_tokens(unix_millis: u64) -> impl FnMut() -> u64 {
    let mut r = Rng::new(unix_millis);
    move || r.next()
}
pub(crate) fn os_token() -> std::io::Result<[u8; 32]> {
    let mut t = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut t)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_compare_does_the_same_work_for_every_guess() {
        let secret = b"abcdef";
        let works: Vec<usize> = [b"xbcdef", b"abcdex", b"abcdef"]
            .iter()
            .map(|guess| fixed_eq(secret, *guess).1)
            .collect();
        assert_eq!(works, [6, 6, 6]);
        assert_eq!(
            vuln_eq(secret, b"xbcdef").1,
            1,
            "the broken one stops at once"
        );
        assert_eq!(fixed_eq(b"ab", b"abc"), (false, 0), "the length is public");
    }

    #[test]
    fn os_tokens_differ() {
        assert_ne!(os_token().unwrap(), os_token().unwrap());
    }
}
