//! RECIPE 620 (interview): hash maps and prefix sums: Two Sum, anagrams, top k, product except self, subarray sums, consecutive runs.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; seeing when a hash map or a running prefix turns an O(n^2) scan into O(n).   Run: cargo run --release --example arrays_strings_hashmap_questions
//! COMMON USES: phone screens and on-sites (NeetCode / Blind 75 / Grind 75 style), counting and deduplication, log processing, windowed statistics.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q1. Two Sum: return indices of two numbers adding to a target (unsorted input, one pass with a hash map). [Easy] [asked: very common]
//! Q4. Contains Duplicate, Valid Anagram and Group Anagrams. [Easy] [asked: very common]
//! Q5. Top K Frequent Elements (hash map + bucket sort). [Medium] [asked: very common]
//! Q6. Product of Array Except Self without division. [Medium] [asked: very common]
//! Q13. Subarray Sum Equals K (prefix sums + hash map). [Medium] [asked: very common]
//! Q14. Longest Consecutive Sequence in O(n) with a hash set. [Medium] [asked: very common]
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

use std::collections::{BTreeMap, HashMap, HashSet};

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
/// Q1. TWO SUM. Given `nums` and `target`, return indices `i < j` with `nums[i] + nums[j] == target`.
/// Exactly one solution is promised in the original; here we return `None` when there is none.
///   nums = [2, 7, 11, 15], target = 9  ->  (0, 1)
///
/// APPROACH. Brute force: all pairs, O(n^2) time, O(1) space. Optimal: ONE PASS with a hash map from value to
/// index. For each x ask "have I already seen target - x?" and only AFTER the lookup insert x, so an element can
/// never pair with itself. O(n) time, O(n) space. Pattern: complement lookup.
/// RUST. `HashMap<i64, usize>`; use `get` then `insert` (the entry API is not needed here). Subtraction on `i64`
/// is safe for small inputs; for full-range `i32` inputs widen to `i64` first to avoid overflow in `target - x`.
/// INTERVIEWER IS TESTING: do you volunteer the brute force, move to a hash map, and handle duplicates
/// ([3,3] target 6) and "same element twice" correctly. Follow-up: sorted input -> two pointers, O(1) space (Q2).
fn two_sum(nums: &[i64], target: i64) -> Option<(usize, usize)> {
    let mut seen: HashMap<i64, usize> = HashMap::new();
    for (j, &x) in nums.iter().enumerate() {
        if let Some(&i) = seen.get(&(target - x)) {
            return Some((i, j));
        }
        seen.insert(x, j);
    }
    None
}
fn two_sum_exists_brute(nums: &[i64], target: i64) -> bool {
    (0..nums.len()).any(|i| (i + 1..nums.len()).any(|j| nums[i] + nums[j] == target))
}
fn q1() {
    let mut rng = Rng::new(1);
    for _ in 0..CASES {
        let n = rng.below(12);
        let nums = rng.vec(n, -10, 10);
        let t = rng.int(-12, 12);
        let got = two_sum(&nums, t);
        assert_eq!(
            got.is_some(),
            two_sum_exists_brute(&nums, t),
            "{nums:?} {t}"
        );
        if let Some((i, j)) = got {
            assert!(i < j && nums[i] + nums[j] == t);
        }
    }
    assert_eq!(two_sum(&[2, 7, 11, 15], 9), Some((0, 1)));
    assert_eq!(two_sum(&[3, 3], 6), Some((0, 1)));
    assert_eq!(two_sum(&[3], 6), None); // 3 must not pair with itself
    assert_eq!(two_sum(&[], 0), None);
}

// ================================================================================================
/// Q4. CONTAINS DUPLICATE; VALID ANAGRAM; GROUP ANAGRAMS.
///   [1,2,3,1] -> true;  "anagram" vs "nagaram" -> true;  ["eat","tea","tan","ate","nat","bat"] -> 3 groups
///
/// APPROACH. Duplicate: sort and compare neighbours O(n log n), or a `HashSet` O(n) (`insert` returns false when
/// present). Anagram: sort both (O(n log n)) or count letters in a `[i32; 26]` (O(n), O(1) space). Group anagrams:
/// key each word by its letter-count signature `[u8; 26]` (O(total chars)) instead of sorting each word
/// (O(total * log len)); both are accepted, the count key is the optimal one.
/// RUST. Arrays implement `Hash + Eq`, so `[u8; 26]` is a legal `HashMap` key. `entry(key).or_default().push(w)`
/// is THE idiom. For Unicode input, count in a `HashMap<char, i32>` instead of assuming `a..z`.
/// INTERVIEWER IS TESTING: choosing the cheaper key, asking about the alphabet, and not forgetting length checks.
fn contains_duplicate(nums: &[i64]) -> bool {
    let mut seen = HashSet::new();
    nums.iter().any(|&x| !seen.insert(x))
}
fn is_anagram(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut cnt = [0i32; 26];
    for (x, y) in a.bytes().zip(b.bytes()) {
        cnt[(x - b'a') as usize] += 1;
        cnt[(y - b'a') as usize] -= 1;
    }
    cnt.iter().all(|&c| c == 0)
}
fn group_anagrams(words: &[String]) -> Vec<Vec<String>> {
    let mut groups: HashMap<[u8; 26], Vec<String>> = HashMap::new();
    for w in words {
        let mut key = [0u8; 26];
        for b in w.bytes() {
            key[(b - b'a') as usize] += 1;
        }
        groups.entry(key).or_default().push(w.clone());
    }
    let mut out: Vec<Vec<String>> = groups.into_values().collect();
    out.iter_mut().for_each(|g| g.sort());
    out.sort(); // HashMap order is random; normalise before comparing
    out
}
fn q4() {
    let mut rng = Rng::new(4);
    for _ in 0..CASES {
        let n = rng.below(8);
        let nums = rng.vec(n, 0, 9);
        let mut s = nums.clone();
        s.sort_unstable();
        s.dedup();
        assert_eq!(contains_duplicate(&nums), s.len() != nums.len());
        let (a, b) = (rng.string("abc", 5), rng.string("abc", 5));
        let (mut sa, mut sb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        sa.sort_unstable();
        sb.sort_unstable();
        assert_eq!(is_anagram(&a, &b), sa == sb);
        let words: Vec<String> = (0..rng.below(8)).map(|_| rng.string("abc", 4)).collect();
        let mut oracle: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for w in &words {
            let mut k: Vec<char> = w.chars().collect();
            k.sort_unstable();
            oracle
                .entry(k.into_iter().collect())
                .or_default()
                .push(w.clone());
        }
        let mut want: Vec<Vec<String>> = oracle.into_values().collect();
        want.iter_mut().for_each(|g| g.sort());
        want.sort();
        assert_eq!(group_anagrams(&words), want);
    }
    let w: Vec<String> = ["eat", "tea", "tan", "ate", "nat", "bat"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(group_anagrams(&w).len(), 3);
}

// ================================================================================================
/// Q5. TOP K FREQUENT ELEMENTS. Return the k most frequent values (any order among ties).
///   [1,1,1,2,2,3], k = 2 -> [1, 2]
///
/// APPROACH. Count with a hash map O(n). Then (a) sort the distinct values by count O(d log d); (b) a size-k
/// min-heap O(d log k); (c) BUCKET SORT by frequency: bucket[c] holds the values that occur c times, c <= n, so
/// walk buckets from high to low: O(n) time and space. Pattern: counting + bucket by frequency.
/// RUST. `*count.entry(x).or_insert(0) += 1` is the counting idiom. For heaps use `BinaryHeap<Reverse<(usize, i64)>>`.
/// `sort_unstable_by_key(|&(v, c)| (Reverse(c), v))` gives a deterministic order when you need one.
/// INTERVIEWER IS TESTING: that you beat O(n log n) when asked, and that you can name the heap alternative.
fn top_k_frequent(nums: &[i64], k: usize) -> Vec<i64> {
    let mut count: HashMap<i64, usize> = HashMap::new();
    for &x in nums {
        *count.entry(x).or_insert(0) += 1;
    }
    let mut buckets: Vec<Vec<i64>> = vec![vec![]; nums.len() + 1];
    for (&v, &c) in &count {
        buckets[c].push(v);
    }
    buckets.into_iter().rev().flatten().take(k).collect()
}
fn q5() {
    let mut rng = Rng::new(5);
    for _ in 0..CASES {
        let n = 1 + rng.below(14);
        let nums = rng.vec(n, 0, 6);
        let mut count: HashMap<i64, usize> = HashMap::new();
        for &x in &nums {
            *count.entry(x).or_insert(0) += 1;
        }
        let k = 1 + rng.below(count.len());
        let got = top_k_frequent(&nums, k);
        let distinct: HashSet<_> = got.iter().collect();
        assert_eq!(got.len(), k);
        assert_eq!(distinct.len(), k);
        let mut got_counts: Vec<usize> = got.iter().map(|v| count[v]).collect();
        got_counts.sort_unstable_by(|a, b| b.cmp(a));
        let mut all: Vec<usize> = count.values().copied().collect();
        all.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(got_counts, all[..k].to_vec(), "{nums:?} k={k}");
    }
    assert_eq!(top_k_frequent(&[1, 1, 1, 2, 2, 3], 2), vec![1, 2]);
}

// ================================================================================================
/// Q6. PRODUCT OF ARRAY EXCEPT SELF. `out[i]` = product of all elements but `nums[i]`, WITHOUT division, O(n).
///   [1,2,3,4] -> [24,12,8,6]
///
/// APPROACH. Brute force O(n^2). Division fails on zeros. Optimal: prefix products pass left-to-right filling
/// `out[i]` with the product of everything before i; then a right-to-left pass multiplies by a running suffix
/// product. O(n) time, O(1) extra space beyond the output. Pattern: prefix/suffix aggregation.
/// RUST. Mutate `out` in place by index; use `i64` (or `checked_mul`) because products overflow quickly; say so.
/// INTERVIEWER IS TESTING: zeros, the O(1) extra-space follow-up, and overflow awareness.
fn product_except_self(nums: &[i64]) -> Vec<i64> {
    let n = nums.len();
    let mut out = vec![1i64; n];
    let mut prefix = 1;
    for i in 0..n {
        out[i] = prefix;
        prefix *= nums[i];
    }
    let mut suffix = 1;
    for i in (0..n).rev() {
        out[i] *= suffix;
        suffix *= nums[i];
    }
    out
}
fn q6() {
    let mut rng = Rng::new(6);
    for _ in 0..CASES {
        let n = rng.below(9);
        let nums = rng.vec(n, -3, 3);
        let want: Vec<i64> = (0..n)
            .map(|i| (0..n).filter(|&j| j != i).map(|j| nums[j]).product())
            .collect();
        assert_eq!(product_except_self(&nums), want, "{nums:?}");
    }
    assert_eq!(product_except_self(&[1, 2, 3, 4]), vec![24, 12, 8, 6]);
    assert_eq!(product_except_self(&[0, 0, 2]), vec![0, 0, 0]);
}

// ================================================================================================
/// Q13. SUBARRAY SUM EQUALS K. Count contiguous subarrays whose sum is exactly k (values may be negative).
///   [1,1,1], k = 2 -> 2;  [1,2,3], k = 3 -> 2
///
/// APPROACH. Brute force O(n^2) (O(n^3) naive). Negatives break the sliding window, so use PREFIX SUMS: a
/// subarray (j, i] sums to k iff `prefix[i] - prefix[j] == k`. Keep a hash map from prefix value to how many times
/// it has occurred; at each i add `count[prefix - k]`. Seed the map with `{0: 1}` for subarrays starting at index 0.
/// O(n) time and space. Same trick: contiguous subarray sums divisible by k (key = prefix mod k).
/// RUST. `counts.get(&(p - k)).copied().unwrap_or(0)`; insert the current prefix AFTER the lookup (k = 0 would
/// otherwise count the empty subarray). For `% k` with negatives use `rem_euclid`.
/// INTERVIEWER IS TESTING: why the window fails with negatives and why `{0:1}` is seeded.
fn subarray_sum_k(nums: &[i64], k: i64) -> usize {
    let mut counts: HashMap<i64, usize> = HashMap::from([(0, 1)]);
    let (mut prefix, mut ans) = (0, 0);
    for &x in nums {
        prefix += x;
        ans += counts.get(&(prefix - k)).copied().unwrap_or(0);
        *counts.entry(prefix).or_insert(0) += 1;
    }
    ans
}
fn q13() {
    let mut rng = Rng::new(13);
    for _ in 0..CASES {
        let n = rng.below(12);
        let v = rng.vec(n, -3, 3);
        let k = rng.int(-4, 4);
        let mut want = 0;
        for l in 0..n {
            for r in l + 1..=n {
                if v[l..r].iter().sum::<i64>() == k {
                    want += 1;
                }
            }
        }
        assert_eq!(subarray_sum_k(&v, k), want, "{v:?} k={k}");
    }
    assert_eq!(subarray_sum_k(&[1, 1, 1], 2), 2);
    assert_eq!(subarray_sum_k(&[0, 0, 0], 0), 6);
}

// ================================================================================================
/// Q14. LONGEST CONSECUTIVE SEQUENCE. Length of the longest run of consecutive integers (any order, duplicates
/// allowed) in O(n).   [100,4,200,1,3,2] -> 4 (1,2,3,4)
///
/// APPROACH. Sort, dedupe and scan runs: O(n log n). Required O(n): put everything in a `HashSet`; only START
/// counting at a value `x` whose predecessor `x - 1` is absent (a run's first element), then walk upward. Each
/// element is visited at most twice overall, so O(n) time, O(n) space. Alternative: union-find / hash of run ends.
/// RUST. Iterate the SET (not the Vec) so duplicates do not cause repeated work; the `x - 1` check is the
/// whole trick. Use `i64` so `x - 1` cannot underflow at `i32::MIN`-like inputs.
/// INTERVIEWER IS TESTING: do you see why the nested loop is not O(n^2), and can you say it aloud.
fn longest_consecutive(nums: &[i64]) -> usize {
    let set: HashSet<i64> = nums.iter().copied().collect();
    let mut best = 0;
    for &x in &set {
        if !set.contains(&(x - 1)) {
            let mut y = x;
            while set.contains(&(y + 1)) {
                y += 1;
            }
            best = best.max((y - x + 1) as usize);
        }
    }
    best
}
fn q14() {
    let mut rng = Rng::new(14);
    for _ in 0..CASES {
        let n = rng.below(14);
        let v = rng.vec(n, -6, 6);
        let mut s = v.clone();
        s.sort_unstable();
        s.dedup();
        let mut want = 0;
        let mut run = 0;
        for i in 0..s.len() {
            run = if i > 0 && s[i] == s[i - 1] + 1 {
                run + 1
            } else {
                1
            };
            want = want.max(run);
        }
        assert_eq!(longest_consecutive(&v), want, "{v:?}");
    }
    assert_eq!(longest_consecutive(&[100, 4, 200, 1, 3, 2]), 4);
    assert_eq!(longest_consecutive(&[]), 0);
}

fn main() {
    let qs: [(&str, fn()); 6] = [
        ("Q1", q1),
        ("Q4", q4),
        ("Q5", q5),
        ("Q6", q6),
        ("Q13", q13),
        ("Q14", q14),
    ];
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
    fn q1_checks() {
        q1();
    }
    #[test]
    fn q4_checks() {
        q4();
    }
    #[test]
    fn q5_checks() {
        q5();
    }
    #[test]
    fn q6_checks() {
        q6();
    }
    #[test]
    fn q13_checks() {
        q13();
    }
    #[test]
    fn q14_checks() {
        q14();
    }

    // behaviour the header promises
    #[test]
    fn two_sum_never_pairs_an_element_with_itself() {
        assert_eq!(two_sum(&[5], 10), None);
        assert_eq!(two_sum(&[1, 5, 5], 10), Some((1, 2)));
    }
    #[test]
    fn prefix_sums_count_zero_sum_runs_with_negatives() {
        assert_eq!(subarray_sum_k(&[0, 0, 0], 0), 6);
        assert_eq!(subarray_sum_k(&[1, -1, 1, -1], 0), 4);
    }
}
