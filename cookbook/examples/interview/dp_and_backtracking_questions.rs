//! RECIPE 621 (interview): dynamic programming on a line: Climbing Stairs, House Robber, LIS, Word Break, Decode Ways.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; recognising the DP state behind a question and writing it four ways.   Run: cargo run --release --example dp_and_backtracking_questions
//! COMMON USES: phone screens and on-sites (NeetCode / Blind 75 / Grind 75 style), counting paths and decodings, tokenising, scheduling.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q1. Climbing Stairs and Min Cost Climbing Stairs (tabulation vs memoisation vs rolling variables). [Easy] [asked: very common]
//! Q2. House Robber I and II (linear and circular). [Medium] [asked: very common]
//! Q4. Longest Increasing Subsequence in O(n^2) and O(n log n). [Medium] [asked: very common]
//! Q7. Word Break. [Medium] [asked: very common]
//! Q8. Decode Ways. [Medium] [asked: very common]
//!
//! THE SET: the dynamic programming and backtracking questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   dp_and_backtracking_questions                one-dimensional DP: Q1 Q2 Q4 Q7 Q8
//!   dp_knapsack_coin_change_questions            coin change and knapsack: Q3 Q11
//!   dp_two_string_questions                      two-string tables: Q5 Q6 Q12
//!   dp_grid_questions                            grid DP: Q9 Q10 Q20
//!   dp_state_machine_questions                   state machines and jumps: Q13 Q14 Q15
//!   dp_matching_interval_questions               matching and interval DP: Q16 Q17 Q18 Q19
//!   backtracking_subsets_permutations_questions  subsets, permutations, combinations: Q21 Q22 Q23
//!   backtracking_strings_grid_questions          strings and grids: Q24 Q25 Q27
//!   backtracking_constraint_questions            constraint search: Q26 Q28 Q29
//!
//! Every question: statement, approach (brute force then optimal, complexity, pattern), Rust wrinkle, the solution(s),
//! a brute-force oracle with 2000 seeded xorshift cases plus edge cases, and what
//! the interviewer is really testing.
//!
//! Question 1 implements tabulation, memoisation with a `HashMap`, memoisation with a
//! `Vec<Option<_>>` and a space-optimised rolling array, and asserts they all agree.
//!
//! DP RECIPE (say it out loud in the interview): (1) define the STATE in words ("best[i] = ... using the first i items"),
//! (2) write the TRANSITION, (3) base cases, (4) iteration ORDER (which neighbours must be ready), (5) the answer cell,
//! (6) optimise space only after it is correct (a row depends only on the previous row -> keep one or two rows).

use std::collections::{HashMap, HashSet};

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
/// Q1. CLIMBING STAIRS (n steps, climb 1 or 2 at a time: how many distinct ways?) and MIN COST CLIMBING STAIRS
/// (`cost[i]` is paid when you leave step i; start on step 0 or 1; reach the top just past the last step).
///   n = 5 -> 8;   cost [10,15,20] -> 15;   cost [1,100,1,1,1,100,1,1,100,1] -> 6
///
/// APPROACH. Brute force: recursion `f(n) = f(n-1) + f(n-2)`, O(2^n). DP state: `ways[i]` = ways to reach step i.
/// The same recurrence, four ways: (1) TABULATION fill `dp[0..=n]` bottom-up, O(n)/O(n); (2) MEMOISATION with a
/// `HashMap<usize,u64>`; (3) MEMOISATION with `Vec<Option<u64>>` (faster, indices are dense); (4) ROLLING two
/// variables, O(n) time O(1) space. Min cost: `best[i] = min(best[i-1] + cost[i-1], best[i-2] + cost[i-2])`.
/// RUST. Memo functions take `&mut` caches: recursion + `&mut HashMap` has no borrow trouble because the cache is
/// only touched between recursive calls (look up, release, recurse, insert). Deep recursion can overflow the stack
/// for n ~ 100k: prefer tabulation then. The answer grows like Fibonacci: `u64` overflows past n = 92.
/// INTERVIEWER IS TESTING: do you spot overlapping subproblems and move recursion -> memo -> table -> O(1) space.
fn stairs_brute(n: usize) -> u64 {
    if n <= 1 {
        1
    } else {
        stairs_brute(n - 1) + stairs_brute(n - 2)
    }
}
fn stairs_tab(n: usize) -> u64 {
    let mut dp = vec![1u64; n + 2];
    for i in 2..=n {
        dp[i] = dp[i - 1] + dp[i - 2];
    }
    dp[n]
}
fn stairs_memo_hash(n: usize, memo: &mut HashMap<usize, u64>) -> u64 {
    if n <= 1 {
        return 1;
    }
    if let Some(&v) = memo.get(&n) {
        return v;
    }
    let v = stairs_memo_hash(n - 1, memo) + stairs_memo_hash(n - 2, memo);
    memo.insert(n, v);
    v
}
fn stairs_memo_vec(n: usize, memo: &mut Vec<Option<u64>>) -> u64 {
    if n <= 1 {
        return 1;
    }
    if let Some(v) = memo[n] {
        return v;
    }
    let v = stairs_memo_vec(n - 1, memo) + stairs_memo_vec(n - 2, memo);
    memo[n] = Some(v);
    v
}
fn stairs_rolling(n: usize) -> u64 {
    let (mut a, mut b) = (1u64, 1u64);
    for _ in 1..n {
        (a, b) = (b, a + b);
    }
    b
}
fn min_cost_climbing(cost: &[u64]) -> u64 {
    let (mut a, mut b) = (0u64, 0u64); // best cost to stand on step i-2 and i-1
    for i in 2..=cost.len() {
        (a, b) = (b, (b + cost[i - 1]).min(a + cost[i - 2]));
    }
    b
}
fn min_cost_brute(cost: &[u64], pos: usize) -> u64 {
    if pos >= cost.len() {
        0
    } else {
        cost[pos] + min_cost_brute(cost, pos + 1).min(min_cost_brute(cost, pos + 2))
    }
}
fn q1() {
    for n in 0..=20 {
        let want = stairs_brute(n);
        assert_eq!(stairs_tab(n), want);
        assert_eq!(stairs_memo_hash(n, &mut HashMap::new()), want);
        assert_eq!(stairs_memo_vec(n, &mut vec![None; n + 1]), want);
        assert_eq!(stairs_rolling(n), want);
    }
    assert_eq!(stairs_rolling(90), stairs_tab(90));
    let mut rng = Rng::new(1);
    for _ in 0..CASES {
        let n = 2 + rng.below(12);
        let cost: Vec<u64> = (0..n).map(|_| rng.below(20) as u64).collect();
        assert_eq!(
            min_cost_climbing(&cost),
            min_cost_brute(&cost, 0).min(min_cost_brute(&cost, 1)),
            "{cost:?}"
        );
    }
    assert_eq!(min_cost_climbing(&[10, 15, 20]), 15);
    assert_eq!(min_cost_climbing(&[1, 100, 1, 1, 1, 100, 1, 1, 100, 1]), 6);
}

// ================================================================================================
/// Q2. HOUSE ROBBER I (max sum of non-adjacent elements) and II (the houses are in a CIRCLE: first and last are adjacent).
///   [2,7,9,3,1] -> 12;   circular [2,3,2] -> 3;   circular [1,2,3,1] -> 4
///
/// APPROACH. Brute force: all subsets with no two adjacent, O(2^n). DP state: `best[i]` = best using the first i houses:
/// `best[i] = max(best[i-1], best[i-2] + nums[i])` ("skip or take"), O(n), O(1) with two rolling variables.
/// Circular: the first and last cannot both be taken, so the answer is `max(rob(nums[1..]), rob(nums[..n-1]))`;
/// the n == 1 case is special (a single house is both first and last). Pattern: 1-D DP with a take/skip choice.
/// RUST. Slicing `&nums[1..]` and `&nums[..n - 1]` reuses the linear solver at zero cost; guard `n == 0` and `n == 1`
/// before computing `n - 1`.
/// INTERVIEWER IS TESTING: the circular reduction to two linear problems, and n = 1.
fn rob(nums: &[i64]) -> i64 {
    let (mut prev2, mut prev1) = (0, 0);
    for &x in nums {
        (prev2, prev1) = (prev1, prev1.max(prev2 + x));
    }
    prev1
}
fn rob_circular(nums: &[i64]) -> i64 {
    match nums.len() {
        0 => 0,
        1 => nums[0],
        n => rob(&nums[1..]).max(rob(&nums[..n - 1])),
    }
}
fn q2() {
    let mut rng = Rng::new(2);
    for _ in 0..CASES {
        let n = rng.below(11);
        let v = rng.vec(n, 0, 9);
        let (mut lin, mut circ) = (0, 0);
        for mask in 0u32..1 << n {
            let take = |i: usize| mask >> i & 1 == 1;
            if (1..n).any(|i| take(i) && take(i - 1)) {
                continue;
            }
            let sum: i64 = (0..n).filter(|&i| take(i)).map(|i| v[i]).sum();
            lin = lin.max(sum);
            if !(n > 1 && take(0) && take(n - 1)) {
                circ = circ.max(sum);
            }
        }
        assert_eq!(rob(&v), lin, "{v:?}");
        assert_eq!(rob_circular(&v), circ, "{v:?}");
    }
    assert_eq!(rob(&[2, 7, 9, 3, 1]), 12);
    assert_eq!(rob_circular(&[2, 3, 2]), 3);
    assert_eq!(rob_circular(&[1, 2, 3, 1]), 4);
}

// ================================================================================================
/// Q4. LONGEST INCREASING SUBSEQUENCE (strictly increasing, not contiguous).
///   [10,9,2,5,3,7,101,18] -> 4 ([2,3,7,101])
///
/// APPROACH. Brute force: all subsets, O(2^n). DP O(n^2): `dp[i]` = LIS ending at i = 1 + max(dp[j]) over j < i with
/// `nums[j] < nums[i]`. O(n log n) PATIENCE SORTING: keep `tails[k]` = smallest possible tail of an increasing subsequence of
/// length k+1; for each x binary-search the first tail >= x (`partition_point(|&t| t < x)`), replace it (or push). `tails`
/// is always sorted, and its length is the answer (it is NOT itself the subsequence). For non-decreasing use `<=`.
/// RUST. `Vec::partition_point` is the std binary search for "first index where the predicate turns false".
/// INTERVIEWER IS TESTING: whether you know the O(n log n) method, and can explain why `tails` is not an actual LIS.
fn lis_n2(nums: &[i64]) -> usize {
    let mut dp = vec![1usize; nums.len()];
    for i in 0..nums.len() {
        for j in 0..i {
            if nums[j] < nums[i] {
                dp[i] = dp[i].max(dp[j] + 1);
            }
        }
    }
    dp.into_iter().max().unwrap_or(0)
}
fn lis_nlogn(nums: &[i64]) -> usize {
    let mut tails: Vec<i64> = Vec::new();
    for &x in nums {
        let k = tails.partition_point(|&t| t < x);
        if k == tails.len() {
            tails.push(x)
        } else {
            tails[k] = x
        }
    }
    tails.len()
}
fn q4() {
    let mut rng = Rng::new(4);
    for _ in 0..CASES {
        let n = rng.below(12);
        let v = rng.vec(n, 0, 9);
        let mut want = 0;
        for mask in 0u32..1 << n {
            let sub: Vec<i64> = (0..n)
                .filter(|&i| mask >> i & 1 == 1)
                .map(|i| v[i])
                .collect();
            if sub.windows(2).all(|w| w[0] < w[1]) {
                want = want.max(sub.len());
            }
        }
        assert_eq!(lis_n2(&v), want, "{v:?}");
        assert_eq!(lis_nlogn(&v), want, "{v:?}");
    }
    assert_eq!(lis_nlogn(&[10, 9, 2, 5, 3, 7, 101, 18]), 4);
    assert_eq!(lis_nlogn(&[7, 7, 7]), 1);
}

// ================================================================================================
/// Q7. WORD BREAK. Can `s` be segmented into a space-separated sequence of dictionary words (words reusable)?
///   "leetcode", ["leet","code"] -> true;   "catsandog", ["cats","dog","sand","and","cat"] -> false
///
/// APPROACH. Brute force: recursion trying every prefix, O(2^n). DP state `dp[i]` = `s[..i]` is segmentable:
/// `dp[i] = OR over j < i of dp[j] && dict.contains(s[j..i])`. O(n^2 * L) with hashing (bounding j by the longest word
/// length gives O(n * maxlen)). Pattern: prefix DP, "last word" choice. Follow-up Word Break II (return all
/// sentences) needs backtracking + memoisation.
/// RUST. Store the dictionary as `HashSet<&str>` and slice `&s[j..i]` (ASCII or char-boundary-safe positions only; for Unicode
/// iterate over `char_indices` boundaries). `dp[0] = true` (empty prefix) is the base case.
/// INTERVIEWER IS TESTING: the base case, the complexity of the substring hashing, and the max-word-length bound.
fn word_break(s: &str, dict: &[&str]) -> bool {
    let words: HashSet<&str> = dict.iter().copied().collect();
    let max_len = dict.iter().map(|w| w.len()).max().unwrap_or(0);
    let mut dp = vec![false; s.len() + 1];
    dp[0] = true;
    for i in 1..=s.len() {
        for j in i.saturating_sub(max_len)..i {
            if dp[j] && words.contains(&s[j..i]) {
                dp[i] = true;
                break;
            }
        }
    }
    dp[s.len()]
}
fn word_break_brute(s: &str, dict: &[&str]) -> bool {
    s.is_empty()
        || dict
            .iter()
            .any(|w| s.starts_with(w) && !w.is_empty() && word_break_brute(&s[w.len()..], dict))
}
fn q7() {
    let mut rng = Rng::new(7);
    for _ in 0..CASES {
        let s = rng.string("ab", 10);
        let words: Vec<String> = (0..1 + rng.below(3))
            .map(|_| rng.string("ab", 3))
            .filter(|w| !w.is_empty())
            .collect();
        let dict: Vec<&str> = words.iter().map(String::as_str).collect();
        assert_eq!(
            word_break(&s, &dict),
            word_break_brute(&s, &dict),
            "{s:?} {dict:?}"
        );
    }
    assert!(word_break("leetcode", &["leet", "code"]));
    assert!(!word_break(
        "catsandog",
        &["cats", "dog", "sand", "and", "cat"]
    ));
    assert!(word_break("applepenapple", &["apple", "pen"]));
}

// ================================================================================================
/// Q8. DECODE WAYS. A message of digits maps 'A'=1 ... 'Z'=26. Count the decodings of a digit string.
///   "12" -> 2 (AB, L);   "226" -> 3;   "06" -> 0;   "10" -> 1;   "100" -> 0
///
/// APPROACH. Brute force: recursion taking one or two digits, O(2^n). DP state `dp[i]` = ways to decode the first i digits:
/// add `dp[i-1]` if digit i is not '0'; add `dp[i-2]` if the two-digit number is in 10..=26. O(n) time, O(1) space with
/// two rolling variables. Pattern: 1-D DP like climbing stairs with validity guards on each step.
/// RUST. Read digits as `bytes`, subtract `b'0'`; use `u64` (counts grow like Fibonacci). Leading zero string -> 0.
/// INTERVIEWER IS TESTING: zero handling ("0", "30", "100") and an empty input policy (here 0).
fn decode_ways(s: &str) -> u64 {
    let b = s.as_bytes();
    if b.is_empty() || b[0] == b'0' {
        return 0;
    }
    let (mut prev2, mut prev1) = (1u64, 1u64); // dp[i-2], dp[i-1] with dp[0] = dp[1] = 1
    for i in 1..b.len() {
        let mut cur = 0;
        if b[i] != b'0' {
            cur += prev1;
        }
        let two = (b[i - 1] - b'0') * 10 + (b[i] - b'0');
        if (10..=26).contains(&two) {
            cur += prev2;
        }
        (prev2, prev1) = (prev1, cur);
    }
    prev1
}
fn decode_brute(b: &[u8]) -> u64 {
    if b.is_empty() {
        return 1;
    }
    if b[0] == b'0' {
        return 0;
    }
    let mut ways = decode_brute(&b[1..]);
    if b.len() >= 2 && (b[0] - b'0') * 10 + (b[1] - b'0') <= 26 {
        ways += decode_brute(&b[2..]);
    }
    ways
}
fn q8() {
    let mut rng = Rng::new(8);
    for _ in 0..CASES {
        let s = rng.string("0123456789", 10);
        let want = if s.is_empty() {
            0
        } else {
            decode_brute(s.as_bytes())
        };
        assert_eq!(decode_ways(&s), want, "{s:?}");
    }
    for (s, want) in [
        ("12", 2),
        ("226", 3),
        ("06", 0),
        ("10", 1),
        ("100", 0),
        ("27", 1),
        ("2101", 1),
    ] {
        assert_eq!(decode_ways(s), want, "{s}");
    }
}

fn main() {
    let qs: [(&str, fn()); 5] = [("Q1", q1), ("Q2", q2), ("Q4", q4), ("Q7", q7), ("Q8", q8)];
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
    fn q2_checks() {
        q2();
    }
    #[test]
    fn q4_checks() {
        q4();
    }
    #[test]
    fn q7_checks() {
        q7();
    }
    #[test]
    fn q8_checks() {
        q8();
    }

    // behaviour the header promises
    #[test]
    fn stairs_agree_at_the_largest_u32_answer() {
        assert_eq!(stairs_tab(46), 2_971_215_073);
        assert!(u32::try_from(stairs_tab(46)).is_ok() && u32::try_from(stairs_tab(47)).is_err());
        assert_eq!(stairs_rolling(46), stairs_tab(46));
    }
    #[test]
    fn line_dp_on_the_classic_inputs() {
        assert_eq!(lis_nlogn(&[10, 9, 2, 5, 3, 7, 101, 18]), 4);
        assert_eq!(lis_nlogn(&[7, 7, 7]), 1); // strictly increasing
        assert_eq!((decode_ways("226"), decode_ways("06")), (3, 0));
        assert!(!word_break(
            "catsandog",
            &["cats", "dog", "sand", "and", "cat"]
        ));
    }
}
