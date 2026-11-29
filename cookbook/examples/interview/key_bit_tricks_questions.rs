//! RECIPE 4757 (interview): bit-manipulation interview questions in Rust: single number I/II/III, popcount, counting bits, reverse bits, powers of two and four, the missing number.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode "bit manipulation" tag), low-level protocol and flag handling, checksums and decoders.   Run: cargo run --release --example key_bit_tricks_questions
//! COMMON USES: parity and checksum fields, XOR to cancel pairs, popcount and lowest-set-bit tricks, bit reversal tables.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 (confirmed reachable, HTTP 200) , https://neetcode.io/practice (HTTP 200) , https://graphics.stanford.edu/~seander/bithacks.html ,
//! https://doc.rust-lang.org/std/primitive.u32.html , https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key
//! FREQUENCY TAGS ARE EDITORIAL JUDGMENT: the LeetCode problem-list pages answered HTTP 403 to curl, so per-company counts could not be confirmed. The question SELECTION follows the
//! interval/greedy/bit sections of the Grind 75 and NeetCode lists linked above (pages reachable; the exact membership of each problem was not machine-checked), and `[asked: ...]` is my own estimate.
//! See also: examples/algorithms/bit_manipulation_real_world_branchless_xor_and_subsets.rs (the XOR and branchless tricks), bit_manipulation_real_world.rs (flags and CIDR) and bit_tricks.rs (the bit toolbox),
//! examples/interview/tries_advanced_questions.rs and tries_binary_xor_questions.rs (Maximum XOR lives there, deliberately not here).
//! Part 4 of 5 of the interval, greedy and bit questions. Before: jump_game_and_greedy_questions.rs (Q10-Q14). Next: key_bit_tricks_with_rust_pitfalls.rs (Q23-Q30).
//!
//! TRY NEXT:
//!   - [S] Predict, then measure: for `q18` compare `count_ones`, Kernighan's loop and a 16-bit lookup table over 10 million random u32; which wins on sparse inputs (`x & rng & rng`) and why?
//!   - [M] Solve `q16` (Single Number II) a third way with a HashMap of counts, then a fourth with the two-variable state machine generalised to "every other number appears 5 times"; derive the state count yourself.
//!
//! QUESTION BANK
//! Q15. Single number (LC 136): every element appears twice except one. [Easy] [asked: very common]
//! Q16. Single number II (LC 137): every element appears three times except one. [Medium] [asked: common]
//! Q17. Single number III (LC 260): two elements appear once, the rest twice. [Medium] [asked: common]
//! Q18. Number of 1 bits (LC 191): the Hamming weight of an integer. [Easy] [asked: very common]
//! Q19. Counting bits (LC 338): the popcount of every number 0..=n in O(n). [Easy] [asked: common]
//! Q20. Reverse bits (LC 190): reverse the bits of a 32-bit integer, and optimise for repeated calls. [Easy] [asked: common]
//! Q21. Power of two (LC 231), and power of four: is n a power of two, with no loops? [Easy] [asked: very common]
//! Q22. Missing number (LC 268): find the missing number in 0..=n. [Easy] [asked: very common]

use std::collections::{HashMap, HashSet};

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
// Q15. Single number. Interviewer: "Every element appears twice except one; find it in O(n) time and O(1) space." Approach: XOR everything: x ^ x = 0 and x ^ 0 = x, and XOR is commutative and
// associative, so pairs cancel in any order. Rust wrinkle: `fold(0, |a, &x| a ^ x)`; works for negative i32 unchanged (XOR is bitwise, no overflow possible).
// Interviewer looks for: the algebraic reason (not "magic"), why a HashSet is O(n) space, and the follow-up that breaks it. Follow-ups: Q16, Q17; missing number (Q22).
// ---------------------------------------------------------------------------------------------------------------------
fn single_number(a: &[i32]) -> i32 {
    a.iter().fold(0, |x, &y| x ^ y)
}
fn q15() {
    assert_eq!(single_number(&[4, 1, 2, 1, 2]), 4);
    assert_eq!(single_number(&[-1]), -1);
    let mut r = Rng(0x600F);
    for _ in 0..2000 {
        let mut a: Vec<i32> = (0..r.below(10)).map(|_| r.int(-50, 50)).collect();
        let lone = r.int(100, 200);
        let mut all: Vec<i32> = a.iter().chain(a.iter()).copied().chain([lone]).collect();
        for i in (1..all.len()).rev() {
            all.swap(i, r.below(i + 1));
        }
        a.clear();
        let mut counts: HashMap<i32, u32> = HashMap::new();
        all.iter().for_each(|&x| *counts.entry(x).or_default() += 1);
        let oracle = counts.into_iter().find(|&(_, c)| c == 1).unwrap().0;
        assert_eq!(single_number(&all), oracle);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. Single number II. Interviewer: "Every element appears three times except one, which appears once. O(n) time, O(1) space." Approach A: for each of the 32 bit positions, count the ones across
// the array; that count mod 3 is the lone number's bit. Approach B (state machine): two words `ones`, `twos` hold a 2-bit counter per bit position cycling 0 -> 1 -> 2 -> 0:
// ones = (ones ^ x) & !twos; twos = (twos ^ x) & !ones. After all numbers, `ones` is the answer. Both O(n), A is easier to explain, B is one pass over all 32 columns at once.
// Rust wrinkle: work in `u32` so shifts and negative numbers are well defined, then `as i32` at the end (two's complement round trip); `1 << bit` with bit <= 31 on u32 is fine, bit = 32 would panic.
// Follow-ups: appears k times except one (generalise the counter), two lone numbers.
// ---------------------------------------------------------------------------------------------------------------------
fn single_number_ii_bits(a: &[i32]) -> i32 {
    let mut out = 0u32;
    for bit in 0..32 {
        let ones = a.iter().filter(|&&x| (x as u32) >> bit & 1 == 1).count();
        if ones % 3 == 1 {
            out |= 1 << bit;
        }
    }
    out as i32
}
fn single_number_ii_state(a: &[i32]) -> i32 {
    let (mut ones, mut twos) = (0u32, 0u32);
    for &x in a {
        let x = x as u32;
        ones = (ones ^ x) & !twos;
        twos = (twos ^ x) & !ones;
    }
    ones as i32
}
fn q16() {
    assert_eq!(single_number_ii_bits(&[2, 2, 3, 2]), 3);
    assert_eq!(single_number_ii_state(&[0, 1, 0, 1, 0, 1, 99]), 99);
    assert_eq!(
        single_number_ii_state(&[-2, -2, 1, 1, -3, 1, -3, -3, -4, -2]),
        -4
    );
    let mut r = Rng(0x6010);
    for _ in 0..2000 {
        let base: Vec<i32> = (0..r.below(6)).map(|_| r.next() as i32).collect();
        let lone = (r.next() as i32) | 1 << 31 & r.next() as i32; // exercise the sign bit sometimes
        let mut all: Vec<i32> = base.iter().flat_map(|&x| [x, x, x]).collect();
        if base.contains(&lone) {
            continue; // the lone value must differ from the tripled ones
        }
        all.push(lone);
        for i in (1..all.len()).rev() {
            all.swap(i, r.below(i + 1));
        }
        assert_eq!(single_number_ii_bits(&all), lone);
        assert_eq!(single_number_ii_state(&all), lone);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q17. Single number III. Interviewer: "Exactly two elements appear once, all others twice. Find both in O(n) time and O(1) space." Approach: XOR everything gives d = a ^ b, nonzero. Pick any set
// bit of d (the lowest: d & -d); a and b differ at that bit, so partitioning the array by it separates a from b, and each half is a Q15 instance (pairs stay together). O(n), O(1).
// Rust wrinkle: `d & d.wrapping_neg()`: plain `-d` panics in debug if d == i32::MIN (negation overflow); `wrapping_neg` is exactly two's complement negation. Return sorted for determinism.
// Follow-ups: three unique numbers (hard), proof that pairs never split across halves.
// ---------------------------------------------------------------------------------------------------------------------
#[allow(clippy::manual_isolate_lowest_one)] // `d & -d` is the trick the question asks for
fn single_number_iii(a: &[i32]) -> (i32, i32) {
    let d = a.iter().fold(0, |x, &y| x ^ y);
    let low = d & d.wrapping_neg();
    let (mut x, mut y) = (0, 0);
    for &v in a {
        if v & low == 0 { x ^= v } else { y ^= v }
    }
    (x.min(y), x.max(y))
}
fn q17() {
    assert_eq!(single_number_iii(&[1, 2, 1, 3, 2, 5]), (3, 5));
    assert_eq!(
        single_number_iii(&[i32::MIN, 0]),
        (i32::MIN, 0),
        "d = i32::MIN: -d would overflow"
    );
    let mut r = Rng(0x6011);
    for _ in 0..2000 {
        let base: Vec<i32> = (0..r.below(8)).map(|_| r.next() as i32).collect();
        let (p, q) = (r.next() as i32, r.next() as i32);
        if p == q || base.contains(&p) || base.contains(&q) {
            continue;
        }
        let mut all: Vec<i32> = base.iter().flat_map(|&x| [x, x]).chain([p, q]).collect();
        for i in (1..all.len()).rev() {
            all.swap(i, r.below(i + 1));
        }
        assert_eq!(single_number_iii(&all), (p.min(q), p.max(q)));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q18. Number of 1 bits. Interviewer: "Return the number of set bits of a 32-bit unsigned integer. Faster than 32 iterations?" Approach: Kernighan: `n &= n - 1` clears the lowest set bit, so the loop runs
// popcount times. Then: `n.count_ones()` (one POPCNT instruction where available); SWAR 5-step; 8/16-bit table. Rust wrinkle: `n >> i` with i = 32 PANICS in debug for u32 ("shift right with
// overflow"); loop `0..32` only. `u32::count_ones()` is the answer a Rust interviewer wants to hear last, after you can derive the others.
// Follow-ups: parity, count over a range (Q19), sparse vs dense inputs and when the table wins.
// ---------------------------------------------------------------------------------------------------------------------
fn hamming_weight_kernighan(mut n: u32) -> u32 {
    let mut c = 0;
    while n != 0 {
        n &= n - 1;
        c += 1;
    }
    c
}
fn hamming_weight_swar(mut n: u32) -> u32 {
    n -= (n >> 1) & 0x5555_5555;
    n = (n & 0x3333_3333) + ((n >> 2) & 0x3333_3333);
    n = (n + (n >> 4)) & 0x0F0F_0F0F;
    n.wrapping_mul(0x0101_0101) >> 24
}
fn q18() {
    let loop_count = |n: u32| (0..32).filter(|&i| n >> i & 1 == 1).count() as u32; // oracle: 32 iterations, never shifting by 32
    for n in (0..=u16::MAX as u32).chain([u32::MAX, 1 << 31, 0x8000_0001]) {
        assert_eq!(hamming_weight_kernighan(n), loop_count(n));
        assert_eq!(hamming_weight_swar(n), loop_count(n));
        assert_eq!(n.count_ones(), loop_count(n));
    }
    let mut r = Rng(0x6012);
    for _ in 0..20_000 {
        let n = r.next() as u32;
        assert_eq!(hamming_weight_swar(n), n.count_ones());
        assert_eq!(hamming_weight_kernighan(n), n.count_ones());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q19. Counting bits. Interviewer: "For each i in 0..=n return its popcount; O(n) total, no per-number popcount call." Approach: DP on a smaller number: bits[i] = bits[i >> 1] + (i & 1), or
// bits[i] = bits[i & (i - 1)] + 1 (drop the lowest set bit). O(n) time and space. Rust wrinkle: `Vec<u32>` with `push` inside a loop from 1; index with usize and shift on usize (`i >> 1`)
// is fine; `i & (i - 1)` is safe for i >= 1 only (i = 0 would underflow in usize), start the loop at 1.
// Follow-ups: sum of popcounts 0..=n in O(log n) (per-bit period counting), total set bits in a range.
// ---------------------------------------------------------------------------------------------------------------------
fn count_bits(n: usize) -> Vec<u32> {
    let mut b = vec![0u32; n + 1];
    for i in 1..=n {
        b[i] = b[i >> 1] + (i & 1) as u32;
    }
    b
}
fn count_bits_lowbit(n: usize) -> Vec<u32> {
    let mut b = vec![0u32; n + 1];
    for i in 1..=n {
        b[i] = b[i & (i - 1)] + 1;
    }
    b
}
fn q19() {
    assert_eq!(count_bits(5), [0, 1, 1, 2, 1, 2]);
    let n = 1 << 16;
    let (a, b) = (count_bits(n), count_bits_lowbit(n));
    assert_eq!(a, b);
    assert!(
        a.iter()
            .enumerate()
            .all(|(i, &c)| c == (i as u32).count_ones())
    );
    assert_eq!(count_bits(0), [0]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q20. Reverse bits. Interviewer: "Reverse the bits of a 32-bit unsigned integer. What if this is called millions of times?" Approach: loop 32 times shifting `out << 1 | n & 1`; or the swap ladder
// (halves, pairs, nibbles, bytes: five masked swaps, branch-free); for repeated calls cache a 256-entry byte table and reverse byte order. Rust wrinkle: `u32::reverse_bits()` is the
// std one-liner (a single RBIT on ARM); the loop must run exactly 32 times and `out << 1` on u32 only drops the top bit, never panics. `swap_bytes` handles the byte-order half of the table trick.
// Follow-ups: reverse bits of u64, of a byte stream, bit-reversal permutation for FFT.
// ---------------------------------------------------------------------------------------------------------------------
fn reverse_bits_loop(mut n: u32) -> u32 {
    let mut out = 0;
    for _ in 0..32 {
        out = out << 1 | n & 1;
        n >>= 1;
    }
    out
}
#[allow(clippy::manual_rotate)] // the first rung of the ladder is the answer, written out on purpose
fn reverse_bits_ladder(mut n: u32) -> u32 {
    n = (n >> 16) | (n << 16);
    n = ((n & 0xFF00_FF00) >> 8) | ((n & 0x00FF_00FF) << 8);
    n = ((n & 0xF0F0_F0F0) >> 4) | ((n & 0x0F0F_0F0F) << 4);
    n = ((n & 0xCCCC_CCCC) >> 2) | ((n & 0x3333_3333) << 2);
    ((n & 0xAAAA_AAAA) >> 1) | ((n & 0x5555_5555) << 1)
}
fn q20() {
    let table: Vec<u8> = (0..=255u8)
        .map(|b| reverse_bits_loop(b as u32).to_be_bytes()[0])
        .collect(); // byte reversal derived from the loop
    let by_table = |n: u32| u32::from_be_bytes(n.to_le_bytes().map(|b| table[b as usize]));
    for n in (0..=u16::MAX as u32).chain([u32::MAX, 1, 1 << 31, 0xDEAD_BEEF]) {
        assert_eq!(reverse_bits_loop(n), n.reverse_bits());
        assert_eq!(reverse_bits_ladder(n), n.reverse_bits());
        assert_eq!(by_table(n), n.reverse_bits());
    }
    assert_eq!(
        reverse_bits_loop(0b0000_0010_1001_0100_0001_1110_1001_1100),
        0b0011_1001_0111_1000_0010_1001_0100_0000
    );
    let mut r = Rng(0x6014);
    for _ in 0..20_000 {
        let n = r.next() as u32;
        assert_eq!(
            reverse_bits_ladder(reverse_bits_ladder(n)),
            n,
            "reversal is an involution"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q21. Power of two (and four). Interviewer: "Is n a power of two, without loops or recursion?" Approach: n > 0 && n & (n - 1) == 0 (a power of two has exactly one set bit; subtracting 1 flips it and
// everything below). Power of four: additionally the bit sits at an even index: n & 0x5555_5555 != 0. Power of three has no bit trick: 3^19 % n == 0 for 32-bit n > 0.
// Rust wrinkle: the `n > 0 &&` must come FIRST: for n = i32::MIN, `n - 1` overflows and panics in debug (short-circuit avoids evaluating it); negatives and zero are not powers of two.
// Follow-ups: round up to the next power of two (`next_power_of_two`, panics/wraps on overflow: `checked_next_power_of_two`), the log2 via `trailing_zeros`.
// ---------------------------------------------------------------------------------------------------------------------
fn is_power_of_two(n: i32) -> bool {
    n > 0 && n & (n - 1) == 0
}
fn is_power_of_four(n: i32) -> bool {
    is_power_of_two(n) && n & 0x5555_5555 != 0
}
fn is_power_of_three(n: i32) -> bool {
    n > 0 && 1_162_261_467 % n == 0
} // 3^19, the largest power of three that fits in i32
fn q21() {
    let pow2: HashSet<i64> = (0..31).map(|i| 1i64 << i).collect();
    let pow4: HashSet<i64> = (0..16).map(|i| 1i64 << (2 * i)).collect();
    let pow3: HashSet<i64> = (0..20).map(|i| 3i64.pow(i)).collect();
    let mut probes: Vec<i32> = (-70_000..70_000).collect();
    probes.extend([
        i32::MIN,
        i32::MIN + 1,
        i32::MAX,
        1 << 30,
        (1 << 30) + 1,
        (1 << 30) - 1,
        1_162_261_467,
        1_162_261_466,
    ]);
    for n in probes {
        assert_eq!(is_power_of_two(n), pow2.contains(&(n as i64)), "{n}");
        assert_eq!(is_power_of_four(n), pow4.contains(&(n as i64)), "{n}");
        assert_eq!(is_power_of_three(n), pow3.contains(&(n as i64)), "{n}");
    }
    assert!(u32::MAX.checked_next_power_of_two().is_none());
}

// ---------------------------------------------------------------------------------------------------------------------
// Q22. Missing number. Interviewer: "nums contains n distinct numbers from 0..=n; find the missing one. O(n) time, O(1) space." Approaches: sum formula n(n+1)/2 - sum; XOR of all indices and values;
// sort + scan; binary search on a sorted array; HashSet (O(n) space). Rust wrinkle: n(n+1)/2 overflows i32 near n = 65_536 (use u64/i64 or the XOR); XOR is overflow-immune. Walk indices with `zip`.
// Follow-ups: two missing numbers (sum and sum of squares, or XOR + partition as in Q17), the first missing positive (cyclic placement).
// ---------------------------------------------------------------------------------------------------------------------
fn missing_number_xor(a: &[u32]) -> u32 {
    a.iter()
        .enumerate()
        .fold(a.len() as u32, |x, (i, &v)| x ^ i as u32 ^ v)
}
fn missing_number_sum(a: &[u32]) -> u32 {
    let n = a.len() as u64;
    (n * (n + 1) / 2 - a.iter().map(|&x| x as u64).sum::<u64>()) as u32
}
fn q22() {
    assert_eq!(missing_number_xor(&[3, 0, 1]), 2);
    assert_eq!(missing_number_sum(&[9, 6, 4, 2, 3, 5, 7, 0, 1]), 8);
    assert_eq!(missing_number_xor(&[0]), 1);
    let mut r = Rng(0x6016);
    for _ in 0..2000 {
        let n = 1 + r.below(300) as u32;
        let hole = r.below(n as usize + 1) as u32;
        let mut v: Vec<u32> = (0..=n).filter(|&x| x != hole).collect();
        for i in (1..v.len()).rev() {
            v.swap(i, r.below(i + 1));
        }
        assert_eq!(missing_number_xor(&v), hole);
        assert_eq!(missing_number_sum(&v), hole);
    }
    let big: Vec<u32> = (0..=200_000u32).filter(|&x| x != 123_456).collect();
    assert_eq!(
        missing_number_sum(&big),
        123_456,
        "the u64 accumulator avoids i32 overflow of n(n+1)/2"
    );
}

fn main() {
    q15();
    println!("Q15: ok");
    q16();
    println!("Q16: ok");
    q17();
    println!("Q17: ok");
    q18();
    println!("Q18: ok");
    q19();
    println!("Q19: ok");
    q20();
    println!("Q20: ok");
    q21();
    println!("Q21: ok");
    q22();
    println!("Q22: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_numbers_and_counts() {
        assert_eq!(single_number(&[4, 1, 2, 1, 2]), 4);
        assert_eq!(single_number_ii_bits(&[0, 1, 0, 1, 0, 1, -99]), -99);
        let (a, b) = single_number_iii(&[1, 2, 1, 3, 2, 5]);
        assert_eq!((a.min(b), a.max(b)), (3, 5));
        assert_eq!(count_bits(5), [0, 1, 1, 2, 1, 2]);
        assert_eq!(missing_number_xor(&[3, 0, 1]), 2);
    }

    #[test]
    fn powers_and_reversal_edge_cases() {
        assert!(is_power_of_two(1) && !is_power_of_two(0) && !is_power_of_two(i32::MIN));
        assert!(is_power_of_four(16) && !is_power_of_four(8));
        assert_eq!(reverse_bits_loop(1), 1 << 31);
        assert_eq!(reverse_bits_ladder(0b1011), reverse_bits_loop(0b1011));
    }
}
