//! How much history the branch predictor keeps.
//!
//! A predictor guesses each branch from the outcomes before it. If the outcomes repeat with a short period, it learns the
//! period and guesses right nearly always. If they repeat with a long period, or never, the history runs out and it
//! guesses wrong about as often as a coin flip does. The same loop over the same number of elements then differs by the
//! cost of a pipeline flush per wrong guess, about 15 to 20 cycles.

use perf_measure::rng::Rng;
use std::hint::black_box;

/// `len` bytes of 0 or 1 that repeat every `period` elements, exactly half of them ones in every period, so the fraction of
/// taken branches is the same for every period and only the predictability changes. `period >= len` is random data.
pub fn pattern(period: usize, len: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng(seed);
    let p = period.min(len).max(1);
    let mut base: Vec<u8> = (0..p).map(|i| (i % 2) as u8).collect();
    for i in (1..p).rev() {
        base.swap(i, r.below(i as u64 + 1) as usize);
    }
    (0..len).map(|i| base[i % p]).collect()
}

/// Counts the ones with a branch the compiler must keep: `black_box` in the taken arm is an empty `asm!` with side effects,
/// so the compiler cannot turn the arm into a select.
#[inline(never)]
pub fn count_branchy(v: &[u8]) -> u64 {
    let mut c = 0u64;
    for &x in v {
        if x != 0 {
            c = black_box(c) + 1;
        }
    }
    c
}

/// The same count with no branch on the data. Its time does not depend on the pattern.
#[inline(never)]
pub fn count_branchless(v: &[u8]) -> u64 {
    v.iter().map(|&x| x as u64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_counts_agree_for_every_period() {
        for period in [1, 2, 3, 16, 100, 1000, 5000] {
            let v = pattern(period, 5000, 9);
            assert_eq!(count_branchy(&v), count_branchless(&v), "period {period}");
        }
    }

    #[test]
    fn pattern_repeats_with_its_period() {
        let v = pattern(7, 100, 3);
        for i in 7..100 {
            assert_eq!(v[i], v[i - 7]);
        }
        for period in [2, 8, 64, 1024] {
            let v = pattern(period, 4096, 5);
            assert_eq!(v.iter().map(|&x| x as usize).sum::<usize>(), 2048, "half ones for period {period}");
        }
    }
}
