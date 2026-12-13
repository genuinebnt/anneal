//! Sorted against unsorted: the same data, the same work, a different order.
//!
//! The sum of the bytes that are at least 128. With random order the comparison is a coin flip and the predictor loses half
//! the time. Sorted, the comparison is false for the first half and true for the second, a single change, and the predictor
//! is right nearly always. The branchless version is the same on both.

use perf_measure::rng::Rng;
use std::hint::black_box;

pub fn data(n: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng(seed);
    (0..n).map(|_| r.next_u64() as u8).collect()
}

/// The branch is kept: `black_box` in the taken arm is an empty `asm!` with side effects, so it cannot become a select.
#[inline(never)]
pub fn sum_big_branchy(v: &[u8]) -> u64 {
    let mut s = 0u64;
    for &x in v {
        if x >= 128 {
            s = black_box(s) + x as u64;
        }
    }
    s
}

#[inline(never)]
pub fn sum_big_branchless(v: &[u8]) -> u64 {
    v.iter().map(|&x| if x >= 128 { x as u64 } else { 0 }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sums_agree_sorted_or_not() {
        let mut v = data(10_000, 4);
        let a = sum_big_branchy(&v);
        assert_eq!(a, sum_big_branchless(&v));
        v.sort_unstable();
        assert_eq!(a, sum_big_branchy(&v));
        assert_eq!(a, v.iter().filter(|&&x| x >= 128).map(|&x| x as u64).sum::<u64>());
    }
}
