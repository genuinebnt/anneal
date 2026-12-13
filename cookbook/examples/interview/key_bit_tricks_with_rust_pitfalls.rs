//! RECIPE 4758 (interview): bit-manipulation interview questions in Rust, part two: add without +, subsets by bitmask, Hamming distances, AND of a range, UTF-8 validation, and two Rust pitfalls (sort keys, shift counts).
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode "bit manipulation" tag), low-level protocol and flag handling, checksums and decoders.   Run: cargo run --release --example key_bit_tricks_with_rust_pitfalls
//! COMMON USES: subset enumeration, Hamming distance in error-correcting codes, UTF-8 and varint decoders, safe shifts with checked_shl and checked_ilog2.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 (confirmed reachable, HTTP 200) , https://neetcode.io/practice (HTTP 200) , https://graphics.stanford.edu/~seander/bithacks.html ,
//! https://doc.rust-lang.org/std/primitive.u32.html , https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key
//! FREQUENCY TAGS ARE EDITORIAL JUDGMENT: the LeetCode problem-list pages answered HTTP 403 to curl, so per-company counts could not be confirmed. The question SELECTION follows the
//! interval/greedy/bit sections of the Grind 75 and NeetCode lists linked above (pages reachable; the exact membership of each problem was not machine-checked), and `[asked: ...]` is my own estimate.
//! See also: examples/algorithms/bit_manipulation_real_world_endianness_and_pitfalls.rs (the shift and overflow pitfalls), bit_manipulation_real_world.rs (flags and CIDR) and bit_tricks.rs (the bit toolbox),
//! examples/interview/tries_advanced_questions.rs and tries_binary_xor_questions.rs (Maximum XOR lives there, deliberately not here).
//! Part 5 of 5 of the interval, greedy and bit questions. Before: key_bit_tricks_questions.rs (Q15-Q22).
//!
//! QUESTION BANK
//! Q23. Sum of two integers (LC 371): add without + or -. [Medium] [asked: common]
//! Q24. Subsets (LC 78) by bitmask: all subsets of a distinct-element array. [Medium] [asked: very common]
//! Q25. Hamming distance (LC 461): the number of differing bit positions. [Easy] [asked: common]
//! Q26. Total Hamming distance (LC 477): the sum over all pairs in O(32 n). [Medium] [asked: occasional]
//! Q27. Bitwise AND of numbers range (LC 201): AND of every integer in [m, n]. [Medium] [asked: common]
//! Q28. UTF-8 validation (LC 393): is a byte sequence valid under the problem's UTF-8 rules? [Medium] [asked: occasional]
//! Q29. Rust: sorting intervals correctly: sort_by_key with Reverse, comparators, `a - b` overflow, and f64 keys. [Medium] [asked: very common]
//! Q30. Rust: shift counts and zero inputs: `1u32 << 32`, `31 - leading_zeros`, `ilog2(0)`, checked_/wrapping_ shifts. [Medium] [asked: common]

use std::cmp::Reverse;
use std::collections::HashSet;

// ---------------------------------------------------------------------------------------------------------------------
// Plumbing: seeded xorshift and helpers.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q23. Sum of two integers. Interviewer: "Add a and b without + or -." Approach: XOR is addition without carries, AND shifted left by one is the carries; repeat until no carry remains:
// (a, b) = (a ^ b, (a & b) << 1). Terminates within 32 rounds for i32 (carries move up one place per round and fall off the top). Rust wrinkle: `+` panics on overflow in debug, so the
// reference result is `wrapping_add`; `(a & b) << 1` on i32 never panics (only the shift COUNT is checked), the lost top bit is the two's complement wrap. Negatives work with no special case.
// Follow-ups: subtraction (add the two's complement), multiplication by shift-add, why this does not terminate with arbitrary-precision negatives (Python).
// ---------------------------------------------------------------------------------------------------------------------
fn get_sum(mut a: i32, mut b: i32) -> i32 {
    while b != 0 {
        let carry = (a & b) << 1;
        a ^= b;
        b = carry;
    }
    a
}
fn q23() {
    for a in -300..300 {
        for b in -300..300 {
            assert_eq!(get_sum(a, b), a + b);
        }
    }
    assert_eq!(get_sum(i32::MAX, 1), i32::MIN, "wraps like wrapping_add");
    let mut r = Rng(0x6017);
    for _ in 0..50_000 {
        let (a, b) = (r.next() as i32, r.next() as i32);
        assert_eq!(get_sum(a, b), a.wrapping_add(b));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q24. Subsets by bitmask. Interviewer: "Return all subsets of a list of distinct integers (the power set)." Approach: every mask in 0..2^n selects a subset (bit i = take nums[i]); O(n 2^n) time, which
// is optimal since that is the output size. Alternatives: backtracking, iterative doubling (`for each x: extend with copies + x`). Rust wrinkle: `1u32 << n` is fine for n <= 31 and panics in debug at
// n = 32; for n <= 63 use u64, beyond that the output cannot fit in memory anyway. `(0..n).filter(|i| mask >> i & 1 == 1)` builds each subset.
// Follow-ups: subsets with duplicates (sort + skip), only k-element subsets (Gosper's hack: bit_manipulation_real_world_branchless_xor_and_subsets.rs), order of output.
// ---------------------------------------------------------------------------------------------------------------------
fn subsets_mask(nums: &[i32]) -> Vec<Vec<i32>> {
    assert!(nums.len() < 32, "mask would not fit in u32");
    (0u32..1 << nums.len())
        .map(|m| {
            (0..nums.len())
                .filter(|&i| m >> i & 1 == 1)
                .map(|i| nums[i])
                .collect()
        })
        .collect()
}
fn subsets_doubling(nums: &[i32]) -> Vec<Vec<i32>> {
    let mut out = vec![vec![]];
    for &x in nums {
        let more: Vec<Vec<i32>> = out
            .iter()
            .map(|s| {
                let mut t = s.clone();
                t.push(x);
                t
            })
            .collect();
        out.extend(more);
    }
    out
}
fn q24() {
    assert_eq!(
        subsets_mask(&[1, 2]),
        [vec![], vec![1], vec![2], vec![1, 2]]
    );
    for n in 0..=10 {
        let nums: Vec<i32> = (0..n).collect();
        let (a, b) = (subsets_mask(&nums), subsets_doubling(&nums));
        assert_eq!(a.len(), 1 << n);
        assert_eq!(
            a, b,
            "both enumerations agree and share the same order for distinct inputs"
        );
        let uniq: HashSet<Vec<i32>> = a.into_iter().collect();
        assert_eq!(uniq.len(), 1 << n);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q25. Hamming distance. Interviewer: "Number of bit positions where x and y differ." Approach: `(x ^ y).count_ones()`: XOR marks the differing bits, popcount counts them. O(1).
// Rust wrinkle: use unsigned or `as u32` before shifting if you hand-roll the loop (arithmetic shift of a negative i32 never reaches 0 and loops forever); `count_ones` exists on signed types too and
// counts the two's complement bits. Follow-ups: Q26, the nearest codeword (error-correcting codes), Hamming distance of byte strings.
// ---------------------------------------------------------------------------------------------------------------------
fn hamming_distance(x: i32, y: i32) -> u32 {
    (x ^ y).count_ones()
}
fn q25() {
    assert_eq!(hamming_distance(1, 4), 2);
    assert_eq!(hamming_distance(3, 1), 1);
    assert_eq!(hamming_distance(-1, 0), 32);
    let mut r = Rng(0x6019);
    for _ in 0..5000 {
        let (x, y) = (r.next() as i32, r.next() as i32);
        let loop_oracle = (0..32)
            .filter(|&i| (x as u32 >> i & 1) != (y as u32 >> i & 1))
            .count() as u32;
        assert_eq!(hamming_distance(x, y), loop_oracle);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q26. Total Hamming distance. Interviewer: "Sum of Hamming distances over all pairs, in better than O(n^2)." Approach: bit positions are independent. For each of 32 positions with `ones`
// numbers having a 1 there, exactly ones * (n - ones) pairs differ. Sum over positions. O(32 n). Rust wrinkle: accumulate in u64: with n up to 10^4 and 32 bits the total is ~1.6e9 and would
// overflow i32; the product `ones * (n - ones)` is computed in u64 before adding. Follow-ups: pairs within a sliding window, weighted bits, the same trick for XOR-sum over pairs.
// ---------------------------------------------------------------------------------------------------------------------
fn total_hamming_distance(a: &[u32]) -> u64 {
    let n = a.len() as u64;
    (0..32)
        .map(|bit| {
            let ones = a.iter().filter(|&&x| x >> bit & 1 == 1).count() as u64;
            ones * (n - ones)
        })
        .sum()
}
fn q26() {
    assert_eq!(total_hamming_distance(&[4, 14, 2]), 6);
    let mut r = Rng(0x601A);
    for _ in 0..500 {
        let a: Vec<u32> = (0..r.below(30))
            .map(|_| r.next() as u32 >> r.below(32))
            .collect();
        let brute: u64 = (0..a.len())
            .flat_map(|i| (i + 1..a.len()).map(move |j| (i, j)))
            .map(|(i, j)| (a[i] ^ a[j]).count_ones() as u64)
            .sum();
        assert_eq!(total_hamming_distance(&a), brute);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q27. Bitwise AND of numbers range. Interviewer: "Return the AND of all integers in [m, n]." Approach: the AND keeps only the COMMON PREFIX of m and n in binary (any lower bit position flips
// somewhere in the range, so it ANDs to 0). Shift both right until equal, counting shifts, then shift back. Or: `while n > m { n &= n - 1 }` (clear lowest set bits of n until it drops to m's prefix).
// O(32). Rust wrinkle: the shift-back `m << shift` where shift <= 31 is safe; if you instead computed `!0 << shift` with shift == 32 it would panic in debug. m = 0 or m == n are the edges.
// Follow-ups: OR of a range, XOR of a range 0..=n (period 4 pattern).
// ---------------------------------------------------------------------------------------------------------------------
fn range_bitwise_and(mut m: u32, mut n: u32) -> u32 {
    let mut shift = 0;
    while m != n {
        m >>= 1;
        n >>= 1;
        shift += 1;
    }
    m << shift
}
fn range_bitwise_and_clear(m: u32, mut n: u32) -> u32 {
    while n > m {
        n &= n - 1;
    }
    n
}
fn q27() {
    assert_eq!(range_bitwise_and(5, 7), 4);
    assert_eq!(range_bitwise_and(0, 0), 0);
    assert_eq!(range_bitwise_and(1, i32::MAX as u32), 0);
    for m in 0..200u32 {
        for n in m..200 {
            let brute = (m..=n).fold(u32::MAX, |a, x| a & x);
            assert_eq!(range_bitwise_and(m, n), brute, "[{m},{n}]");
            assert_eq!(range_bitwise_and_clear(m, n), brute);
        }
    }
    assert_eq!(
        range_bitwise_and(i32::MAX as u32 - 3, i32::MAX as u32),
        i32::MAX as u32 - 3
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Q28. UTF-8 validation. Interviewer: "data is a list of integers, only the least significant 8 bits of each matter. Is it a valid UTF-8 encoding (1 to 4 bytes per character)?" Approach: scan
// with a counter of remaining continuation bytes: if 0, the byte must be 0xxxxxxx (1), 110xxxxx (2), 1110xxxx (3) or 11110xxx (4), set the count; else it must match 10xxxxxx. At the end the
// counter must be 0. O(n). Rust wrinkle: `b & 0xFF` first; mask tests like `b >> 5 == 0b110`. The problem's rules are LOOSER than real UTF-8: it accepts overlong encodings (C0 80) and surrogates
// that `std::str::from_utf8` rejects. So the oracle is an implication (from_utf8 ok => accepted) plus an independent range-based parser; know the difference when asked "is this real UTF-8?".
// Follow-ups: the strict version (reject overlong, surrogates, > U+10FFFF: see the Unicode standard table 3-7), streaming validation across chunk boundaries.
// ---------------------------------------------------------------------------------------------------------------------
fn valid_utf8(data: &[i32]) -> bool {
    let mut need = 0;
    for &x in data {
        let b = (x & 0xFF) as u8;
        if need == 0 {
            need = match b {
                _ if b >> 7 == 0 => 0,
                _ if b >> 5 == 0b110 => 1,
                _ if b >> 4 == 0b1110 => 2,
                _ if b >> 3 == 0b11110 => 3,
                _ => return false,
            };
        } else if b >> 6 == 0b10 {
            need -= 1;
        } else {
            return false;
        }
    }
    need == 0
}
/// Independent oracle: parse greedily with byte RANGES (a different formulation of the same loose rules).
fn utf8_loose_oracle(b: &[u8]) -> bool {
    let cont = |x: &u8| (0x80..=0xBF).contains(x);
    match b.split_first() {
        None => true,
        Some((0x00..=0x7F, rest)) => utf8_loose_oracle(rest),
        Some((0xC0..=0xDF, rest)) => {
            !rest.is_empty() && cont(&rest[0]) && utf8_loose_oracle(&rest[1..])
        }
        Some((0xE0..=0xEF, rest)) => {
            rest.len() >= 2 && rest[..2].iter().all(cont) && utf8_loose_oracle(&rest[2..])
        }
        Some((0xF0..=0xF7, rest)) => {
            rest.len() >= 3 && rest[..3].iter().all(cont) && utf8_loose_oracle(&rest[3..])
        }
        _ => false,
    }
}
fn q28() {
    assert!(
        valid_utf8(&[197, 130, 1])
            && !valid_utf8(&[235, 140, 4])
            && valid_utf8(&[])
            && !valid_utf8(&[0xC3])
    );
    assert!(valid_utf8(&[0x1_00 | 0x41]), "only the low 8 bits matter");
    let mut r = Rng(0x601C);
    for _ in 0..20_000 {
        let bytes: Vec<u8> = if r.below(2) == 0 {
            let s: String = (0..r.below(6))
                .map(|_| char::from_u32([0x41, 0xE9, 0x20AC, 0x1F600][r.below(4)]).unwrap())
                .collect();
            s.into_bytes() // valid by construction
        } else {
            (0..r.below(5))
                .map(|_| [0x41u8, 0x80, 0xBF, 0xC3, 0xE2, 0xF0, 0xF8, 0xC0][r.below(8)])
                .collect()
        };
        let data: Vec<i32> = bytes
            .iter()
            .map(|&b| b as i32 | (r.below(3) as i32) << 8)
            .collect(); // junk above bit 7
        assert_eq!(valid_utf8(&data), utf8_loose_oracle(&bytes), "{bytes:02x?}");
        if std::str::from_utf8(&bytes).is_ok() {
            assert!(
                valid_utf8(&data),
                "real UTF-8 must always pass the looser check"
            );
        }
    }
    assert!(
        valid_utf8(&[0xC0, 0x80])
            && std::str::from_utf8(std::hint::black_box(&[0xC0u8, 0x80])).is_err(),
        "overlong NUL: accepted by LC 393, rejected by Rust"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Q29. Rust: sorting intervals correctly. Interviewer: "Sort intervals by start; ties by larger end first. Now sort by descending start. Your comparator `a.0 - b.0` passed my samples; why do I
// reject it?" Answer: subtraction overflows for extreme i32 (and returns a number, not an Ordering). Use `sort_by_key(|x| (x.0, Reverse(x.1)))`: tuples compare lexicographically and `Reverse`
// flips one component. For descending: `sort_by_key(|x| Reverse(x.0))`. f64 keys are not `Ord` (NaN): `sort_by(|a, b| a.total_cmp(b))` or `partial_cmp().unwrap()` (panics on NaN).
// `sort_unstable_by_key` is faster and fine when equal keys are indistinguishable; `sort_by_key` is STABLE (keeps input order for equal keys), which matters for multi-pass sorting. `sort_by_cached_key`
// when the key is expensive. Interviewer looks for: stability awareness, no subtraction comparators, total order for floats. Follow-ups: sort by a key borrowed from the element (lifetime issue with sort_by_key).
// ---------------------------------------------------------------------------------------------------------------------
fn q29() {
    let bad_cmp = |a: &i32, b: &i32| a.wrapping_sub(*b).cmp(&0); // what `a - b` computes in release builds (debug would panic)
    assert_eq!(
        bad_cmp(&i32::MIN, &1),
        std::cmp::Ordering::Greater,
        "i32::MIN - 1 wraps to MAX: the broken comparator says MIN > 1"
    );
    assert!(i32::MIN.cmp(&1).is_lt());
    let mut v = vec![(3, 5), (1, 2), (3, 9), (1, 7), (2, 2)];
    v.sort_by_key(|x| (x.0, Reverse(x.1)));
    assert_eq!(v, [(1, 7), (1, 2), (2, 2), (3, 9), (3, 5)]);
    v.sort_by_key(|x| Reverse(x.0));
    assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [3, 3, 2, 1, 1]);
    // Stability: equal keys keep their relative order under sort_by_key. Oracle: sort pairs by (key, original index).
    let mut r = Rng(0x601D);
    for _ in 0..500 {
        let items: Vec<(i32, usize)> = (0..r.below(20)).map(|i| (r.int(0, 3), i)).collect();
        let mut stable = items.clone();
        stable.sort_by_key(|x| x.0);
        let mut oracle = items.clone();
        oracle.sort_by_key(|x| (x.0, x.1));
        assert_eq!(stable, oracle, "sort_by_key is stable");
    }
    // Floats: total_cmp gives a total order (NaN sorts last), partial_cmp().unwrap() would panic on NaN.
    let mut f = [2.5, f64::NAN, -1.0, 0.0, 1.0];
    f.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(&f[..4], [-1.0, 0.0, 1.0, 2.5]);
    assert!(f[4].is_nan());
    assert!(f64::NAN.partial_cmp(&1.0).is_none());
}

// ---------------------------------------------------------------------------------------------------------------------
// Q30. Rust: shift counts and zero inputs. Interviewer: "You compute the position of the highest set bit as `31 - n.leading_zeros()` and a mask as `1u32 << k`. What breaks?" Answer: (1) for n = 0,
// `leading_zeros()` is 32 and `31 - 32` underflows u32: PANIC in debug (wraps in release); use `n.checked_ilog2()` (None for 0) or `32 - leading_zeros` as a bit LENGTH. `ilog2(0)` itself panics.
// (2) `1u32 << k` with k >= 32 panics in debug and in release silently becomes `1 << (k % 32)`: use `checked_shl` (None), `wrapping_shl` (masks the count, rarely what you want), or branch.
// (3) `<<` never checks the VALUE overflowing, only the count: `0xFFu8 << 4` is 0xF0. (4) `>>` is arithmetic on signed, logical on unsigned. (5) `rotate_left` keeps bits; counts are taken modulo the width.
// Interviewer looks for: knowing debug-vs-release differences, picking checked_/wrapping_ deliberately. Follow-ups: `overflowing_shl`, `u128`, `NonZeroU32::ilog2` (no zero case by type).
// ---------------------------------------------------------------------------------------------------------------------
fn highest_set_bit(n: u32) -> Option<u32> {
    n.checked_ilog2()
}
fn mask_below(k: u32) -> u32 {
    1u32.checked_shl(k).map_or(u32::MAX, |m| m - 1)
} // k >= 32 means "all bits"
fn q30() {
    assert_eq!(0u32.leading_zeros(), 32);
    assert_eq!(
        0u32.checked_sub(1),
        None,
        "what 31 - 32 would be on a u32 zero case: no value, a panic in debug"
    );
    assert_eq!(highest_set_bit(0), None);
    assert_eq!(highest_set_bit(1), Some(0));
    assert_eq!(highest_set_bit(u32::MAX), Some(31));
    for n in (1..=u16::MAX as u32).chain([u32::MAX, 1 << 31]) {
        assert_eq!(highest_set_bit(n), Some(31 - n.leading_zeros()));
        assert_eq!(n.ilog2(), 31 - n.leading_zeros());
        assert_eq!(
            32 - n.leading_zeros(),
            (0..32).filter(|&i| n >> i != 0).count() as u32,
            "bit length"
        );
    }
    assert_eq!(1u32.checked_shl(32), None);
    assert_eq!(
        1u32.wrapping_shl(33),
        2,
        "wrapping_shl masks the COUNT: 33 acts as 1"
    );
    assert_eq!(1u32.overflowing_shl(32), (1, true));
    assert_eq!(mask_below(0), 0);
    assert_eq!(mask_below(5), 0b11111);
    assert_eq!(mask_below(31), 0x7FFF_FFFF);
    assert_eq!(mask_below(32), u32::MAX);
    assert_eq!(mask_below(1000), u32::MAX);
    assert_eq!(
        0xFFu8 << std::hint::black_box(4),
        0xF0,
        "bits shifted out are lost without any panic"
    );
    let minus_16 = -16i32;
    assert_eq!(minus_16 >> 2, -4);
    assert_eq!(((-16i32) as u32) >> 2, 0x3FFF_FFFC);
    assert_eq!(0x8000_0001u32.rotate_left(1), 3);
    assert_eq!(0x1234_5678u32.swap_bytes(), 0x7856_3412);
    assert_eq!(
        0x1234_5678u32.rotate_left(32 + 4),
        0x1234_5678u32.rotate_left(4),
        "rotate counts wrap modulo the width"
    );
}

fn main() {
    q23();
    println!("Q23: ok");
    q24();
    println!("Q24: ok");
    q25();
    println!("Q25: ok");
    q26();
    println!("Q26: ok");
    q27();
    println!("Q27: ok");
    q28();
    println!("Q28: ok");
    q29();
    println!("Q29: ok");
    q30();
    println!("Q30: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_examples() {
        assert_eq!(
            (get_sum(2, 3), get_sum(-2, 3), get_sum(-5, -7)),
            (5, 1, -12)
        );
        assert_eq!(subsets_mask(&[1, 2, 3]).len(), 8);
        assert_eq!(hamming_distance(1, 4), 2);
        assert_eq!(total_hamming_distance(&[4, 14, 2]), 6);
        assert_eq!(range_bitwise_and(5, 7), 4);
        assert!(valid_utf8(&[197, 130, 1]) && !valid_utf8(&[235, 140, 4]));
    }

    #[test]
    fn shift_helpers_handle_zero_and_32() {
        assert_eq!(highest_set_bit(0), None);
        assert_eq!(highest_set_bit(1 << 31), Some(31));
        assert_eq!(mask_below(0), 0);
        assert_eq!(mask_below(32), u32::MAX);
    }
}
