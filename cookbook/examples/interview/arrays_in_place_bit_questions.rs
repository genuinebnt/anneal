//! RECIPE 4702 (interview): in-place array tricks and bits: rotate and dedupe, First Missing Positive, Boyer-Moore, XOR, Next Permutation.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; answering in O(1) extra space by reusing the input or the bits of an integer.   Run: cargo run --release --example arrays_in_place_bit_questions
//! COMMON USES: phone screens and on-sites, compaction and dedupe passes, flag and mask handling, permutation generators.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q11. Rotate Array (three reversals), Move Zeroes and Remove Duplicates in place. [Easy] [asked: very common]
//! Q24. First Missing Positive, Majority Element (Boyer-Moore) and Single Number I/II. [Hard] [asked: common]
//! Q25. Count Bits, Reverse Bits, Power of Two, Sum of Two Integers without `+`. [Easy] [asked: common]
//! Q26. 3Sum Closest and Next Permutation. [Medium] [asked: common]
//!
//! THE SET: the arrays and strings questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   arrays_strings_hashmap_questions        hash maps and prefix sums: Q1 Q4 Q5 Q6 Q13 Q14
//!   arrays_two_pointers_questions           two pointers: Q2 Q3 Q12
//!   arrays_kadane_stock_interval_questions  Kadane, stocks and intervals: Q7 Q8 Q9 Q10
//!   arrays_in_place_bit_questions           in place and bits: Q11 Q24 Q25 Q26
//!   strings_sliding_window_questions        sliding windows and palindromes: Q15 Q16 Q17 Q18
//!   strings_parsing_questions               parsing and string building: Q19 Q20 Q21
//!   arrays_matrix_binary_search_questions   matrices and binary search: Q22 Q23 Q27
//!
//! Every question: statement, approach (brute force then optimal, complexity, pattern), Rust wrinkle, the solution,
//! a brute-force oracle with 2000 seeded xorshift cases plus edge cases, and what the interviewer is really testing.

use std::collections::{BTreeSet, HashSet};

// ------------------------------------------------------------------------------------------------
// test harness: deterministic xorshift64 so every run is identical and needs no `rand` crate
// ------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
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
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn vec(&mut self, n: usize, lo: i64, hi: i64) -> Vec<i64> {
        (0..n).map(|_| self.int(lo, hi)).collect()
    }
    fn string(&mut self, alphabet: &str, max_len: usize) -> String {
        let a: Vec<char> = alphabet.chars().collect();
        let n = self.below(max_len + 1);
        (0..n).map(|_| a[self.below(a.len())]).collect()
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}
const CASES: usize = 2000;

// ================================================================================================
/// Q11. ROTATE ARRAY (right by k, in place, O(1) space); MOVE ZEROES (stable, in place); REMOVE DUPLICATES from a
/// sorted array in place (keep each value at most once; follow-up: at most twice) and return the new length.
///   rotate [1..7] k=3 -> [5,6,7,1,2,3,4];  move [0,1,0,3,12] -> [1,3,12,0,0];  dedupe [0,0,1,1,1,2] -> 3
///
/// APPROACH. Rotate: extra array O(n) space, or THREE REVERSALS: reverse all, reverse the first k, reverse the
/// rest. O(n) time, O(1) space. Move zeroes and dedupe use the READ/WRITE (slow/fast) two-pointer pattern: `write`
/// marks the end of the kept prefix, `read` scans. Allow-at-most-m duplicates generalises by comparing
/// `nums[read]` with `nums[write - m]`.
/// RUST. `k %= n` first (and guard n == 0: `%` by zero panics). `slice.reverse()`, `nums[..k].reverse()`,
/// `nums.swap(i, j)`. Know that std has `rotate_right`, but the interviewer wants the reversal trick.
/// INTERVIEWER IS TESTING: k > n, empty input, and minimising writes in Move Zeroes.
fn rotate_right(nums: &mut [i64], k: usize) {
    let n = nums.len();
    if n == 0 {
        return;
    }
    let k = k % n;
    nums.reverse();
    nums[..k].reverse();
    nums[k..].reverse();
}
fn move_zeroes(nums: &mut [i64]) {
    let mut write = 0;
    for read in 0..nums.len() {
        if nums[read] != 0 {
            nums.swap(write, read);
            write += 1;
        }
    }
}
fn dedup_at_most(nums: &mut [i64], m: usize) -> usize {
    let mut write = 0;
    for read in 0..nums.len() {
        if write < m || nums[read] != nums[write - m] {
            nums[write] = nums[read];
            write += 1;
        }
    }
    write
}
fn q11() {
    let mut rng = Rng::new(11);
    for _ in 0..CASES {
        let n = rng.below(10);
        let v = rng.vec(n, 0, 3);
        let k = rng.below(25);
        let mut a = v.clone();
        rotate_right(&mut a, k);
        let mut want = vec![0; n];
        for i in 0..n {
            want[(i + k) % n] = v[i];
        }
        assert_eq!(a, want, "{v:?} k={k}");
        let mut z = v.clone();
        move_zeroes(&mut z);
        let mut want: Vec<i64> = v.iter().copied().filter(|&x| x != 0).collect();
        want.resize(n, 0);
        assert_eq!(z, want);
        let mut s = v.clone();
        s.sort_unstable();
        for m in [1usize, 2] {
            let mut t = s.clone();
            let len = dedup_at_most(&mut t, m);
            let mut want = vec![];
            for &x in &s {
                if want.iter().filter(|&&y| y == x).count() < m {
                    want.push(x);
                }
            }
            assert_eq!(&t[..len], &want[..], "m={m} {s:?}");
        }
    }
    let mut a: Vec<i64> = (1..=7).collect();
    rotate_right(&mut a, 3);
    assert_eq!(a, vec![5, 6, 7, 1, 2, 3, 4]);
    rotate_right(&mut [], 5);
}

// ================================================================================================
/// Q24. FIRST MISSING POSITIVE (O(n) time, O(1) space); MAJORITY ELEMENT (> n/2, Boyer-Moore); SINGLE NUMBER I
/// (everything twice but one) and II (everything three times but one).
///   [3,4,-1,1] -> 2;  [2,2,1,1,1,2,2] -> 2;  [4,1,2,1,2] -> 4;  [2,2,3,2] -> 3
///
/// APPROACH. First missing positive: the answer is in 1..=n+1, so use the array itself as a hash set: CYCLIC
/// SORT, swapping each value v in 1..=n to index v-1 until the slot holds its value or the value is out of range;
/// then the first index with `nums[i] != i + 1` gives the answer. O(n) because every swap places one value for
/// good. Majority: sort-and-middle O(n log n), hash counts O(n) space, or BOYER-MOORE VOTING: keep a candidate and a
/// counter, O(n) time O(1) space (valid because a majority survives pairing-off). Single I: XOR everything
/// (x ^ x = 0). Single II: count each bit position modulo 3.
/// RUST. `nums.swap(i, j)` sidesteps the double-borrow; compute the target index in a local before swapping.
/// Cast `i32 -> usize` only AFTER checking `> 0`. For single II build the answer in `u32` then cast back to `i32`.
/// INTERVIEWER IS TESTING: duplicates in cyclic sort (the `nums[target] != nums[i]` guard prevents an infinite loop).
fn first_missing_positive(nums: &mut [i32]) -> i32 {
    let n = nums.len();
    for i in 0..n {
        while nums[i] > 0 && (nums[i] as usize) <= n && nums[nums[i] as usize - 1] != nums[i] {
            let j = nums[i] as usize - 1;
            nums.swap(i, j);
        }
    }
    (0..n)
        .find(|&i| nums[i] != i as i32 + 1)
        .map_or(n as i32 + 1, |i| i as i32 + 1)
}
fn majority_element(nums: &[i64]) -> i64 {
    let (mut cand, mut count) = (nums[0], 0);
    for &x in nums {
        if count == 0 {
            cand = x;
        }
        count += if x == cand { 1 } else { -1 };
    }
    cand
}
fn single_number(nums: &[i64]) -> i64 {
    nums.iter().fold(0, |a, &x| a ^ x)
}
fn single_number_ii(nums: &[i32]) -> i32 {
    let mut res = 0u32;
    for bit in 0..32 {
        let ones = nums.iter().filter(|&&x| (x >> bit) & 1 == 1).count();
        if ones % 3 != 0 {
            res |= 1 << bit;
        }
    }
    res as i32
}
fn q24() {
    let mut rng = Rng::new(24);
    for _ in 0..CASES {
        let n = rng.below(10);
        let v: Vec<i32> = (0..n).map(|_| rng.int(-2, 11) as i32).collect();
        let set: HashSet<i32> = v.iter().copied().collect();
        let want = (1..).find(|x| !set.contains(x)).unwrap();
        let mut w = v.clone();
        assert_eq!(first_missing_positive(&mut w), want, "{v:?}");
        // majority: construct an array in which one value fills more than half
        let m = 1 + rng.below(9);
        let maj = rng.int(-3, 3);
        let mut a: Vec<i64> = vec![maj; m / 2 + 1];
        a.extend((0..m - m / 2 - 1).map(|_| rng.int(-3, 3)));
        rng.shuffle(&mut a);
        assert_eq!(majority_element(&a), maj, "{a:?}");
        // single number I and II
        let (s, k) = (rng.int(-20, 20), 1 + rng.below(4));
        let mut pairs: Vec<i64> = vec![s];
        let mut triples: Vec<i32> = vec![s as i32];
        for i in 0..k {
            let x = 100 + i as i64 * 7 + rng.int(0, 5);
            pairs.extend([x, x]);
            triples.extend([x as i32; 3]);
        }
        rng.shuffle(&mut pairs);
        rng.shuffle(&mut triples);
        assert_eq!(single_number(&pairs), s);
        assert_eq!(single_number_ii(&triples), s as i32);
    }
    assert_eq!(first_missing_positive(&mut [3, 4, -1, 1]), 2);
    assert_eq!(first_missing_positive(&mut [1, 1]), 2); // duplicate guard avoids an infinite swap loop
    assert_eq!(first_missing_positive(&mut [7, 8, 9]), 1);
    assert_eq!(single_number_ii(&[-5, 2, 2, 2]), -5);
}

// ================================================================================================
/// Q25. BIT QUESTIONS: COUNT BITS (popcount of 0..=n), REVERSE BITS (u32), POWER OF TWO, SUM OF TWO INTEGERS
/// WITHOUT `+`/`-`.
///   count_bits(5) -> [0,1,1,2,1,2];  reverse_bits(0b1011) -> 0xD000_0000;  is_pow2(16) -> true;  add(1,2) -> 3
///
/// APPROACH. Count bits: DP `bits[i] = bits[i >> 1] + (i & 1)` gives all answers in O(n) (instead of O(n log n)
/// with a per-number loop; Kernighan's `x &= x - 1` loop costs one step per set bit). Reverse: shift the result
/// left and pull bits off the input's low end, 32 iterations. Power of two: a positive number with exactly one set
/// bit, `n > 0 && n & (n - 1) == 0`. Add without `+`: `a ^ b` is the sum ignoring carries, `(a & b) << 1` the
/// carries; repeat until no carry. Terminates for two's-complement i32 because the carry shifts out of the top.
/// RUST. `n - 1` on `i32::MIN` would panic in debug builds: the `n > 0` test short-circuits first. Use
/// `wrapping_add` as the oracle, and note `u32::count_ones`, `reverse_bits`, `is_power_of_two` exist in std.
/// INTERVIEWER IS TESTING: operator precedence in Rust (`&` binds tighter than `==` here, unlike C) and signed overflow.
fn count_bits(n: usize) -> Vec<u32> {
    let mut bits = vec![0u32; n + 1];
    for i in 1..=n {
        bits[i] = bits[i >> 1] + (i as u32 & 1);
    }
    bits
}
fn hamming_weight(mut x: u32) -> u32 {
    let mut c = 0;
    while x != 0 {
        x &= x - 1; // clear lowest set bit
        c += 1;
    }
    c
}
fn reverse_bits(mut x: u32) -> u32 {
    let mut r = 0u32;
    for _ in 0..32 {
        r = (r << 1) | (x & 1);
        x >>= 1;
    }
    r
}
fn is_power_of_two(n: i32) -> bool {
    n > 0 && n & (n - 1) == 0
}
fn add_no_plus(mut a: i32, mut b: i32) -> i32 {
    while b != 0 {
        let carry = (a & b) << 1;
        a ^= b;
        b = carry;
    }
    a
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn q25() {
    let bits = count_bits(1000);
    for i in 0..=1000usize {
        assert_eq!(bits[i], (i as u32).count_ones());
    }
    let mut rng = Rng::new(25);
    for _ in 0..CASES {
        let x = rng.next() as u32;
        assert_eq!(reverse_bits(x), x.reverse_bits());
        assert_eq!(hamming_weight(x), x.count_ones());
        let n = rng.next() as i32 >> rng.below(32); // spread of magnitudes, both signs
        assert_eq!(
            is_power_of_two(n),
            n > 0 && (0..31).any(|p| 1i32 << p == n),
            "{n}"
        );
        let (a, b) = (
            rng.next() as i32 >> rng.below(31),
            rng.next() as i32 >> rng.below(31),
        );
        assert_eq!(add_no_plus(a, b), a.wrapping_add(b), "{a} {b}");
    }
    for p in 0..31 {
        assert!(is_power_of_two(1 << p));
    }
    for n in [0, -1, i32::MIN, i32::MAX, 3, 6] {
        assert!(!is_power_of_two(n));
    }
    assert_eq!(add_no_plus(-1, 1), 0);
    assert_eq!(add_no_plus(i32::MAX, 1), i32::MIN);
    assert_eq!(reverse_bits(0b1011), 0xD000_0000);
}

// ================================================================================================
/// Q26. 3SUM CLOSEST and NEXT PERMUTATION.
///   [-1,2,1,-4], target 1 -> 2 (-1 + 2 + 1);   [1,2,3] -> [1,3,2];  [3,2,1] -> [1,2,3];  [1,1,5] -> [1,5,1]
///
/// APPROACH. 3Sum closest: sort, fix i, two pointers on the rest, tracking the sum with the smallest
/// `|sum - target|`; O(n^2), O(1). Return early on an exact hit. Next permutation (lexicographic): (1) find the
/// rightmost `i` with `v[i] < v[i+1]` (the PIVOT); if none, the array is the last permutation, reverse it;
/// (2) find the rightmost `j` with `v[j] > v[pivot]`; (3) swap them; (4) reverse the suffix after the pivot.
/// O(n) time, O(1) space.
/// RUST. Use `abs_diff` for distances (no overflow, no sign mistakes). In next_permutation a descending suffix is
/// found by walking an index down with a `while i > 0` guard; `slice::reverse` and `swap` do the rest. `std`
/// has no `next_permutation`; the itertools crate does, but you must write it by hand in an interview.
/// INTERVIEWER IS TESTING: duplicates in next permutation (use `>=` when walking back), and the suffix-reverse step.
fn three_sum_closest(nums: &[i64], target: i64) -> i64 {
    let mut v = nums.to_vec();
    v.sort_unstable();
    let mut best = v[0] + v[1] + v[2];
    for i in 0..v.len() - 2 {
        let (mut l, mut r) = (i + 1, v.len() - 1);
        while l < r {
            let s = v[i] + v[l] + v[r];
            if s.abs_diff(target) < best.abs_diff(target) {
                best = s;
            }
            match s.cmp(&target) {
                std::cmp::Ordering::Less => l += 1,
                std::cmp::Ordering::Greater => r -= 1,
                std::cmp::Ordering::Equal => return s,
            }
        }
    }
    best
}
fn next_permutation(v: &mut [i32]) -> bool {
    let n = v.len();
    if n < 2 {
        return false;
    }
    let mut i = n - 1;
    while i > 0 && v[i - 1] >= v[i] {
        i -= 1;
    }
    if i == 0 {
        v.reverse();
        return false;
    }
    let pivot = i - 1;
    let mut j = n - 1;
    while v[j] <= v[pivot] {
        j -= 1;
    }
    v.swap(pivot, j);
    v[i..].reverse();
    true
}
fn all_perms(v: &mut Vec<i32>, k: usize, out: &mut BTreeSet<Vec<i32>>) {
    if k == v.len() {
        out.insert(v.clone());
        return;
    }
    for i in k..v.len() {
        v.swap(k, i);
        all_perms(v, k + 1, out);
        v.swap(k, i);
    }
}
fn q26() {
    let mut rng = Rng::new(26);
    for _ in 0..CASES {
        let n = 3 + rng.below(7);
        let v = rng.vec(n, -8, 8);
        let t = rng.int(-20, 20);
        let mut want = i64::MAX;
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    want = want.min((v[i] + v[j] + v[k]).abs_diff(t) as i64);
                }
            }
        }
        assert_eq!(
            three_sum_closest(&v, t).abs_diff(t) as i64,
            want,
            "{v:?} {t}"
        );
        let m = 1 + rng.below(6);
        let p: Vec<i32> = (0..m).map(|_| rng.below(4) as i32).collect();
        let mut perms = BTreeSet::new();
        all_perms(&mut p.clone(), 0, &mut perms);
        let successor = perms
            .range::<Vec<i32>, _>((std::ops::Bound::Excluded(&p), std::ops::Bound::Unbounded))
            .next();
        let mut q = p.clone();
        let had_next = next_permutation(&mut q);
        match successor {
            Some(s) => {
                assert!(had_next);
                assert_eq!(&q, s, "{p:?}");
            }
            None => {
                assert!(!had_next);
                assert_eq!(&q, perms.iter().next().unwrap());
            }
        }
    }
    assert_eq!(three_sum_closest(&[-1, 2, 1, -4], 1), 2);
    let mut a = [1, 1, 5];
    next_permutation(&mut a);
    assert_eq!(a, [1, 5, 1]);
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q11", q11), ("Q24", q24), ("Q25", q25), ("Q26", q26)];
    for (name, q) in qs {
        q();
        println!("{name}: ok");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q11_checks() {
        q11();
    }
    #[test]
    fn q24_checks() {
        q24();
    }
    #[test]
    fn q25_checks() {
        q25();
    }
    #[test]
    fn q26_checks() {
        q26();
    }

    // behaviour the header promises
    #[test]
    fn next_permutation_steps_in_lexicographic_order() {
        let mut v = [1, 2, 3];
        assert!(next_permutation(&mut v));
        assert_eq!(v, [1, 3, 2]);
        assert_eq!(first_missing_positive(&mut [7, 8, 9]), 1);
    }
    #[test]
    fn bit_tricks_handle_signs_and_edges() {
        assert_eq!(add_no_plus(-7, 3), -4);
        assert_eq!(reverse_bits(1), 1 << 31);
        assert!(!is_power_of_two(0) && !is_power_of_two(-8) && is_power_of_two(1024));
    }
}
