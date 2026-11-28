//! RECIPE 4711 (interview): backtracking basics: Subsets I and II, Permutations I and II, Combination Sum I and II.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; the choose, explore, unchoose shape, and skipping equal siblings to dedupe.   Run: cargo run --release --example backtracking_subsets_permutations_questions
//! COMMON USES: phone screens and on-sites, generating test cases, search spaces, configuration enumeration.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q21. Subsets I and II (with duplicates). [Medium] [asked: very common]
//! Q22. Permutations I and II (with duplicates). [Medium] [asked: very common]
//! Q23. Combination Sum I and II. [Medium] [asked: very common]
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
//! BACKTRACKING RECIPE: CHOOSE (push), EXPLORE (recurse), UNCHOOSE (pop); prune early; dedupe duplicates by sorting
//! and skipping equal siblings (`j > start && v[j] == v[j - 1]`), never by hashing results.

use std::collections::{BTreeSet, HashMap};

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

// Copied from Q3 (dp_knapsack_coin_change_questions.rs) so this file runs on its own.
fn coin_ways(coins: &[usize], amount: usize) -> u64 {
    let mut dp = vec![0u64; amount + 1];
    dp[0] = 1;
    for &c in coins {
        for a in c..=amount {
            dp[a] += dp[a - c];
        }
    }
    dp[amount]
}

// ================================================================================================
/// Q21. SUBSETS I (distinct numbers, return all subsets) and SUBSETS II (input may contain duplicates, return each distinct
/// subset once).   [1,2,3] -> 8 subsets;   [1,2,2] -> [[],[1],[1,2],[1,2,2],[2],[2,2]]
///
/// APPROACH. Bitmask over 2^n masks is the oracle. Backtracking CHOOSE / EXPLORE / UNCHOOSE: at each index either skip or take
/// (I), or the "for j in start.." form that records the current path at every node (used for II). For II: SORT, and inside
/// the loop skip `nums[j] == nums[j-1]` when `j > start` (the same value may be taken once per depth). O(n * 2^n) time and
/// output size. Never dedupe with a `HashSet` of results unless asked: it costs memory and hides the real insight.
/// RUST. `cur: &mut Vec<_>` with push/pop; `out.push(cur.clone())` copies only at the leaves/nodes that are results.
/// INTERVIEWER IS TESTING: the unchoose step, and the `j > start` (not `j > 0`) guard.
fn subsets(nums: &[i64]) -> Vec<Vec<i64>> {
    fn go(i: usize, nums: &[i64], cur: &mut Vec<i64>, out: &mut Vec<Vec<i64>>) {
        if i == nums.len() {
            out.push(cur.clone());
            return;
        }
        go(i + 1, nums, cur, out); // skip
        cur.push(nums[i]); // choose
        go(i + 1, nums, cur, out); // explore
        cur.pop(); // unchoose
    }
    let mut out = vec![];
    go(0, nums, &mut vec![], &mut out);
    out
}
fn subsets_with_dup(nums: &[i64]) -> Vec<Vec<i64>> {
    fn go(start: usize, v: &[i64], cur: &mut Vec<i64>, out: &mut Vec<Vec<i64>>) {
        out.push(cur.clone());
        for j in start..v.len() {
            if j > start && v[j] == v[j - 1] {
                continue;
            }
            cur.push(v[j]);
            go(j + 1, v, cur, out);
            cur.pop();
        }
    }
    let mut v = nums.to_vec();
    v.sort_unstable();
    let mut out = vec![];
    go(0, &v, &mut vec![], &mut out);
    out
}
fn q21() {
    let mut rng = Rng::new(21);
    for _ in 0..CASES {
        let n = rng.below(8);
        let v = rng.vec(n, 0, 4);
        let masks: BTreeSet<Vec<i64>> = (0u32..1 << n)
            .map(|m| {
                let mut s: Vec<i64> = (0..n).filter(|&i| m >> i & 1 == 1).map(|i| v[i]).collect();
                s.sort_unstable();
                s
            })
            .collect();
        let got = subsets_with_dup(&v);
        let got_set: BTreeSet<Vec<i64>> = got.iter().cloned().collect();
        assert_eq!(
            got.len(),
            got_set.len(),
            "duplicate subset emitted for {v:?}"
        );
        assert_eq!(got_set, masks, "{v:?}");
        let mut distinct = v.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(subsets(&distinct).len(), 1 << distinct.len());
    }
    assert_eq!(
        subsets_with_dup(&[2, 1, 2]),
        vec![
            vec![],
            vec![1],
            vec![1, 2],
            vec![1, 2, 2],
            vec![2],
            vec![2, 2]
        ]
    );
}

// ================================================================================================
/// Q22. PERMUTATIONS I (distinct numbers) and II (duplicates allowed, return unique permutations).
///   [1,2,3] -> 6 permutations;   [1,1,2] -> [[1,1,2],[1,2,1],[2,1,1]]
///
/// APPROACH. I: swap-based backtracking: fix position k, swap each later element into it, recurse, swap back (unchoose).
/// O(n * n!) . II: SORT, keep a `used[]` array, build the permutation position by position, and skip `v[i]` if it equals
/// `v[i-1]` and `v[i-1]` is NOT currently used (equal values must be taken left-to-right). Count of results
/// is n! / prod(c!). Oracle: all permutations from the swap method collected into a `BTreeSet`.
/// RUST. Swapping two elements of one `Vec` is `v.swap(a, b)` (no double-borrow issue). `used: Vec<bool>` passed `&mut`.
/// INTERVIEWER IS TESTING: that the duplicate rule is `!used[i - 1]`, and that you can state the output count.
fn permutations(nums: &[i64]) -> Vec<Vec<i64>> {
    fn go(k: usize, v: &mut Vec<i64>, out: &mut Vec<Vec<i64>>) {
        if k == v.len() {
            out.push(v.clone());
            return;
        }
        for i in k..v.len() {
            v.swap(k, i);
            go(k + 1, v, out);
            v.swap(k, i);
        }
    }
    let mut out = vec![];
    go(0, &mut nums.to_vec(), &mut out);
    out
}
fn permutations_unique(nums: &[i64]) -> Vec<Vec<i64>> {
    fn go(v: &[i64], used: &mut Vec<bool>, cur: &mut Vec<i64>, out: &mut Vec<Vec<i64>>) {
        if cur.len() == v.len() {
            out.push(cur.clone());
            return;
        }
        for i in 0..v.len() {
            if used[i] || (i > 0 && v[i] == v[i - 1] && !used[i - 1]) {
                continue;
            }
            used[i] = true;
            cur.push(v[i]);
            go(v, used, cur, out);
            cur.pop();
            used[i] = false;
        }
    }
    let mut v = nums.to_vec();
    v.sort_unstable();
    let mut out = vec![];
    go(&v, &mut vec![false; v.len()], &mut vec![], &mut out);
    out
}
fn q22() {
    let mut rng = Rng::new(22);
    for _ in 0..CASES {
        let n = rng.below(7);
        let v = rng.vec(n, 0, 3);
        let all: BTreeSet<Vec<i64>> = permutations(&v).into_iter().collect();
        let got = permutations_unique(&v);
        assert_eq!(got.len(), all.len(), "emitted duplicates for {v:?}");
        assert_eq!(got.iter().cloned().collect::<BTreeSet<_>>(), all);
        let mut counts: HashMap<i64, usize> = HashMap::new();
        v.iter().for_each(|&x| *counts.entry(x).or_insert(0) += 1);
        let fact = |k: usize| (1..=k).product::<usize>();
        assert_eq!(
            got.len(),
            fact(n) / counts.values().map(|&c| fact(c)).product::<usize>()
        );
        let mut distinct = v.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(permutations(&distinct).len(), fact(distinct.len()));
    }
    assert_eq!(
        permutations_unique(&[1, 1, 2]),
        vec![vec![1, 1, 2], vec![1, 2, 1], vec![2, 1, 1]]
    );
}

// ================================================================================================
/// Q23. COMBINATION SUM I (candidates distinct, each usable unlimited times) and II (candidates may repeat, each used once).
/// Return all unique combinations summing to target.
///   I: [2,3,6,7], 7 -> [[2,2,3],[7]];   II: [10,1,2,7,6,1,5], 8 -> [[1,1,6],[1,2,5],[1,7],[2,6]]
///
/// APPROACH. Sort, then DFS with a `start` index so combinations are generated in non-decreasing order (no permutation
/// duplicates). I recurses with the SAME index (reuse); II recurses with `i + 1` and skips equal siblings (`i > start &&
/// c[i] == c[i-1]`). PRUNE: since sorted, `break` as soon as a candidate exceeds the remainder. Complexity is output
/// sensitive; worst case exponential in target / min candidate. The count for I equals Coin Change II (Q3), used as an oracle.
/// RUST. Take `remain: i64` (or check `c <= remain` before subtracting) so the unsigned remainder never underflows.
/// INTERVIEWER IS TESTING: pruning with sort+break, and the difference between reuse (same index) and no reuse (`i + 1`).
fn combination_sum(cands: &[usize], target: usize) -> Vec<Vec<usize>> {
    fn go(
        start: usize,
        remain: usize,
        c: &[usize],
        cur: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if remain == 0 {
            out.push(cur.clone());
            return;
        }
        for i in start..c.len() {
            if c[i] > remain {
                break;
            }
            cur.push(c[i]);
            go(i, remain - c[i], c, cur, out);
            cur.pop();
        }
    }
    let mut c = cands.to_vec();
    c.sort_unstable();
    let mut out = vec![];
    go(0, target, &c, &mut vec![], &mut out);
    out
}
fn combination_sum2(cands: &[usize], target: usize) -> Vec<Vec<usize>> {
    fn go(
        start: usize,
        remain: usize,
        c: &[usize],
        cur: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if remain == 0 {
            out.push(cur.clone());
            return;
        }
        for i in start..c.len() {
            if c[i] > remain {
                break;
            }
            if i > start && c[i] == c[i - 1] {
                continue;
            }
            cur.push(c[i]);
            go(i + 1, remain - c[i], c, cur, out);
            cur.pop();
        }
    }
    let mut c = cands.to_vec();
    c.sort_unstable();
    let mut out = vec![];
    go(0, target, &c, &mut vec![], &mut out);
    out
}
fn q23() {
    let mut rng = Rng::new(23);
    for _ in 0..CASES {
        let mut c: Vec<usize> = (0..1 + rng.below(4)).map(|_| 1 + rng.below(6)).collect();
        c.sort_unstable();
        c.dedup();
        let target = rng.below(14);
        let got = combination_sum(&c, target);
        assert!(got.iter().all(|x| x.iter().sum::<usize>() == target));
        assert_eq!(got.len() as u64, coin_ways(&c, target), "{c:?} {target}");
        let n = rng.below(9);
        let d: Vec<usize> = (0..n).map(|_| 1 + rng.below(5)).collect();
        let want: BTreeSet<Vec<usize>> = (0u32..1 << n)
            .map(|m| {
                let mut s: Vec<usize> = (0..n).filter(|&i| m >> i & 1 == 1).map(|i| d[i]).collect();
                s.sort_unstable();
                s
            })
            .filter(|s| s.iter().sum::<usize>() == target)
            .collect();
        let got2 = combination_sum2(&d, target);
        assert_eq!(got2.len(), want.len(), "duplicates for {d:?} {target}");
        assert_eq!(got2.into_iter().collect::<BTreeSet<_>>(), want);
    }
    assert_eq!(
        combination_sum(&[2, 3, 6, 7], 7),
        vec![vec![2, 2, 3], vec![7]]
    );
    assert_eq!(
        combination_sum2(&[10, 1, 2, 7, 6, 1, 5], 8),
        vec![vec![1, 1, 6], vec![1, 2, 5], vec![1, 7], vec![2, 6]]
    );
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q21", q21), ("Q22", q22), ("Q23", q23)];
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
    fn q21_checks() {
        q21();
    }
    #[test]
    fn q22_checks() {
        q22();
    }
    #[test]
    fn q23_checks() {
        q23();
    }

    // behaviour the header promises
    #[test]
    fn duplicates_are_skipped_not_hashed_away() {
        assert_eq!(subsets(&[1, 2, 3]).len(), 8);
        assert_eq!(subsets_with_dup(&[1, 2, 2]).len(), 6);
        assert_eq!(permutations_unique(&[1, 1, 2]).len(), 3);
        assert_eq!(combination_sum2(&[10, 1, 2, 7, 6, 1, 5], 8).len(), 4);
    }
}
