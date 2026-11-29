//! RECIPE 4701 (interview): running best and sorted sweeps: Maximum Subarray (Kadane), Maximum Product, the stock questions, interval merging.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; carrying the best answer so far in one pass, and sorting intervals before a sweep.   Run: cargo run --release --example arrays_kadane_stock_interval_questions
//! COMMON USES: phone screens and on-sites, price and metric series, calendar and booking code, range merging.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q7. Maximum Subarray (Kadane), with indices and the circular follow-up. [Medium] [asked: very common]
//! Q8. Maximum Product Subarray. [Medium] [asked: common]
//! Q9. Best Time to Buy and Sell Stock I, II, III (and IV with k transactions). [Easy] [asked: very common]
//! Q10. Merge Intervals, Insert Interval and Non-overlapping Intervals. [Medium] [asked: very common]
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
/// Q7. MAXIMUM SUBARRAY (KADANE). Largest sum of a non-empty contiguous subarray. Follow-ups: return the
/// indices; CIRCULAR array (subarray may wrap around the end).
///   [-2,1,-3,4,-1,2,1,-5,4] -> 6 (the subarray [4,-1,2,1])
///
/// APPROACH. Brute force O(n^2) over all (start, end) with prefix sums. Kadane: `cur = max(x, cur + x)`,
/// `best = max(best, cur)`: a negative running sum can only hurt, so restart. O(n) time, O(1) space. DP state:
/// best sum of a subarray ENDING at i. Circular: answer = max(plain Kadane, total - minimum subarray), except when
/// every element is negative (then total - min = 0 would mean an empty subarray) -> use the plain answer.
/// RUST. Initialise from `nums[0]`, not `0` or `i64::MIN` + addition (overflow). Use half-open `[l, r)` indices.
/// INTERVIEWER IS TESTING: all-negative input, the restart rule for indices, and the circular all-negative trap.
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn kadane(nums: &[i64]) -> (i64, usize, usize) {
    let (mut best, mut best_l, mut best_r) = (nums[0], 0, 1);
    let (mut cur, mut cur_l) = (nums[0], 0);
    for i in 1..nums.len() {
        if cur < 0 {
            cur = nums[i];
            cur_l = i;
        } else {
            cur += nums[i];
        }
        if cur > best {
            (best, best_l, best_r) = (cur, cur_l, i + 1);
        }
    }
    (best, best_l, best_r)
}
fn max_circular(nums: &[i64]) -> i64 {
    let total: i64 = nums.iter().sum();
    let max_plain = kadane(nums).0;
    let negated: Vec<i64> = nums.iter().map(|x| -x).collect();
    let min_sub = -kadane(&negated).0;
    if max_plain < 0 {
        max_plain
    } else {
        max_plain.max(total - min_sub)
    }
}
fn q7() {
    let mut rng = Rng::new(7);
    for _ in 0..CASES {
        let n = 1 + rng.below(10);
        let nums = rng.vec(n, -6, 6);
        let mut want = i64::MIN;
        for l in 0..n {
            for r in l + 1..=n {
                want = want.max(nums[l..r].iter().sum());
            }
        }
        let (b, l, r) = kadane(&nums);
        assert_eq!(b, want, "{nums:?}");
        assert_eq!(nums[l..r].iter().sum::<i64>(), b);
        let mut circ = i64::MIN;
        for s in 0..n {
            let mut acc = 0;
            for len in 1..=n {
                acc += nums[(s + len - 1) % n];
                circ = circ.max(acc);
            }
        }
        assert_eq!(max_circular(&nums), circ, "{nums:?}");
    }
    assert_eq!(kadane(&[-2, 1, -3, 4, -1, 2, 1, -5, 4]), (6, 3, 7));
    assert_eq!(max_circular(&[-3, -2, -3]), -2);
    assert_eq!(max_circular(&[5, -3, 5]), 10);
}

// ================================================================================================
/// Q8. MAXIMUM PRODUCT SUBARRAY. Largest product of a non-empty contiguous subarray (values may be negative/zero).
///   [2,3,-2,4] -> 6;  [-2,0,-1] -> 0
///
/// APPROACH. Brute force O(n^2). Track BOTH the max and min product ending at i: a negative number swaps their
/// roles, so the smallest (most negative) product may become the largest. `hi = max(x, hi*x, lo*x)`,
/// `lo = min(x, hi*x, lo*x)` using the OLD values. O(n) time, O(1) space. DP with two states.
/// RUST. Compute both new values from copies of the old ones (a classic bug is updating `hi` first and then
/// using it for `lo`). `i64` here; real inputs can overflow, mention `checked_mul`.
/// INTERVIEWER IS TESTING: why keeping only the max fails, zeros resetting the run, and a single negative.
fn max_product_subarray(nums: &[i64]) -> i64 {
    let (mut hi, mut lo, mut best) = (nums[0], nums[0], nums[0]);
    for &x in &nums[1..] {
        let (a, b) = (hi * x, lo * x);
        hi = x.max(a).max(b);
        lo = x.min(a).min(b);
        best = best.max(hi);
    }
    best
}
fn q8() {
    let mut rng = Rng::new(8);
    for _ in 0..CASES {
        let n = 1 + rng.below(9);
        let nums = rng.vec(n, -3, 3);
        let mut want = i64::MIN;
        for l in 0..n {
            for r in l + 1..=n {
                want = want.max(nums[l..r].iter().product());
            }
        }
        assert_eq!(max_product_subarray(&nums), want, "{nums:?}");
    }
    assert_eq!(max_product_subarray(&[2, 3, -2, 4]), 6);
    assert_eq!(max_product_subarray(&[-2, 0, -1]), 0);
    assert_eq!(max_product_subarray(&[-2]), -2);
}

// ================================================================================================
/// Q9. BEST TIME TO BUY AND SELL STOCK. I: one transaction. II: unlimited transactions. III: at most two.
/// IV: at most k. (You must sell before buying again; the cooldown variant lives in the DP file.)
///   [7,1,5,3,6,4] -> I: 5, II: 7, III: 7
///
/// APPROACH. I: track the minimum price so far, best = max(best, p - min): O(n). II: sum every positive day-to-day
/// rise (greedy equals the optimum because profit decomposes into rises). III/IV: state machine DP with
/// `buy[j]` (best cash while holding during the j-th transaction) and `sell[j]` (best cash after j sells):
/// O(n*k) time, O(k) space; when `k >= n/2` it collapses to II. Brute force: exhaustive recursion over
/// (day, holding, transactions left).
/// RUST. Use `i64` and a large negative sentinel such as `i64::MIN / 2` so adding a price cannot overflow.
/// INTERVIEWER IS TESTING: that you derive III from a state machine, not special-case two passes.
fn stock_one(p: &[i64]) -> i64 {
    let mut min = i64::MAX;
    let mut best = 0;
    for &x in p {
        min = min.min(x);
        best = best.max(x - min);
    }
    best
}
fn stock_two(p: &[i64]) -> i64 {
    p.windows(2).map(|w| (w[1] - w[0]).max(0)).sum()
}
fn stock_k(p: &[i64], k: usize) -> i64 {
    if k >= p.len() / 2 {
        return stock_two(p);
    }
    let neg = i64::MIN / 2;
    let (mut buy, mut sell) = (vec![neg; k + 1], vec![0i64; k + 1]);
    for &x in p {
        for j in 1..=k {
            buy[j] = buy[j].max(sell[j - 1] - x);
            sell[j] = sell[j].max(buy[j] + x);
        }
    }
    sell[k]
}
fn stock_brute(p: &[i64], i: usize, holding: bool, left: usize) -> i64 {
    if i == p.len() {
        return 0;
    }
    let skip = stock_brute(p, i + 1, holding, left);
    if holding {
        skip.max(p[i] + stock_brute(p, i + 1, false, left))
    } else if left > 0 {
        skip.max(-p[i] + stock_brute(p, i + 1, true, left - 1))
    } else {
        skip
    }
}
fn q9() {
    let mut rng = Rng::new(9);
    for _ in 0..CASES {
        let n = rng.below(10);
        let p = rng.vec(n, 0, 9);
        assert_eq!(stock_one(&p), stock_brute(&p, 0, false, 1), "{p:?}");
        assert_eq!(
            stock_two(&p),
            stock_brute(&p, 0, false, usize::MAX),
            "{p:?}"
        );
        for k in [2usize, 3] {
            assert_eq!(stock_k(&p, k), stock_brute(&p, 0, false, k), "k={k} {p:?}");
        }
    }
    let p = [7, 1, 5, 3, 6, 4];
    assert_eq!((stock_one(&p), stock_two(&p), stock_k(&p, 2)), (5, 7, 7));
    assert_eq!(stock_one(&[7, 6, 4, 3, 1]), 0);
}

// ================================================================================================
/// Q10. MERGE INTERVALS; INSERT INTERVAL; NON-OVERLAPPING INTERVALS.
///   merge [[1,3],[2,6],[8,10],[15,18]] -> [[1,6],[8,10],[15,18]]
///   insert [[1,3],[6,9]] + [2,5] -> [[1,5],[6,9]];  erase-overlap [[1,2],[2,3],[3,4],[1,3]] -> remove 1
///
/// APPROACH. Merge: sort by start, sweep keeping the last output interval; if `start <= last.end` extend,
/// else push. O(n log n). Insert (already sorted and disjoint): one linear pass in three phases (before / overlapping
/// / after), O(n), no sort. Min removals so the rest do not overlap: the interval-scheduling greedy: sort by END,
/// keep an interval iff its start >= last kept end; answer = n - kept. Pattern: sort + sweep / greedy by earliest finish.
/// RUST. `sort_unstable_by_key(|&(s, _)| s)`; `out.last_mut()` gives `Option<&mut (i64, i64)>` to extend in place.
/// Touching intervals ([1,2],[2,3]) merge in Merge Intervals but do NOT overlap in Erase Overlap: read the statement.
/// INTERVIEWER IS TESTING: the sort key, the `<=` vs `<` boundary, and proving the earliest-end greedy.
type Iv = (i64, i64);
fn merge_intervals(mut v: Vec<Iv>) -> Vec<Iv> {
    v.sort_unstable_by_key(|&(s, _)| s);
    let mut out: Vec<Iv> = Vec::new();
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}
fn insert_interval(v: &[Iv], new: Iv) -> Vec<Iv> {
    let (mut out, mut cur, mut i) = (vec![], new, 0);
    while i < v.len() && v[i].1 < cur.0 {
        out.push(v[i]);
        i += 1;
    }
    while i < v.len() && v[i].0 <= cur.1 {
        cur = (cur.0.min(v[i].0), cur.1.max(v[i].1));
        i += 1;
    }
    out.push(cur);
    out.extend_from_slice(&v[i..]);
    out
}
fn erase_overlap_intervals(mut v: Vec<Iv>) -> usize {
    v.sort_unstable_by_key(|&(_, e)| e);
    let (mut kept, mut end) = (0, i64::MIN);
    for (s, e) in v.iter().copied() {
        if s >= end {
            kept += 1;
            end = e;
        }
    }
    v.len() - kept
}
fn merge_oracle(mut v: Vec<Iv>) -> Vec<Iv> {
    // repeat "merge any overlapping pair" to a fixpoint; no sorting trick involved
    loop {
        let mut changed = false;
        'scan: for i in 0..v.len() {
            for j in i + 1..v.len() {
                if v[i].0.max(v[j].0) <= v[i].1.min(v[j].1) {
                    v[i] = (v[i].0.min(v[j].0), v[i].1.max(v[j].1));
                    v.remove(j);
                    changed = true;
                    break 'scan;
                }
            }
        }
        if !changed {
            v.sort_unstable();
            return v;
        }
    }
}
fn q10() {
    let mut rng = Rng::new(10);
    let gen_iv = |rng: &mut Rng| -> Iv {
        let s = rng.int(0, 15);
        (s, s + rng.int(1, 4)) // non-empty intervals
    };
    for _ in 0..CASES {
        let n = rng.below(8);
        let v: Vec<Iv> = (0..n).map(|_| gen_iv(&mut rng)).collect();
        assert_eq!(merge_intervals(v.clone()), merge_oracle(v.clone()), "{v:?}");
        let base = merge_oracle(v.clone());
        let new = gen_iv(&mut rng);
        let mut with_new = base.clone();
        with_new.push(new);
        assert_eq!(
            insert_interval(&base, new),
            merge_oracle(with_new),
            "{base:?} + {new:?}"
        );
        // erase-overlap oracle: best subset with pairwise s2 >= e1 (touching is fine); n <= 8 so 2^n subsets
        let mut best_kept = 0;
        for mask in 0u32..(1 << n) {
            let mut chosen: Vec<Iv> = (0..n)
                .filter(|&i| mask >> i & 1 == 1)
                .map(|i| v[i])
                .collect();
            chosen.sort_unstable_by_key(|&(s, e)| (e, s));
            let ok = chosen.windows(2).all(|w| w[1].0 >= w[0].1);
            if ok {
                best_kept = best_kept.max(chosen.len());
            }
        }
        assert_eq!(erase_overlap_intervals(v.clone()), n - best_kept, "{v:?}");
    }
    assert_eq!(
        merge_intervals(vec![(1, 3), (2, 6), (8, 10), (15, 18)]),
        vec![(1, 6), (8, 10), (15, 18)]
    );
    assert_eq!(
        insert_interval(&[(1, 3), (6, 9)], (2, 5)),
        vec![(1, 5), (6, 9)]
    );
    assert_eq!(
        erase_overlap_intervals(vec![(1, 2), (2, 3), (3, 4), (1, 3)]),
        1
    );
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q7", q7), ("Q8", q8), ("Q9", q9), ("Q10", q10)];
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
    fn q7_checks() {
        q7();
    }
    #[test]
    fn q8_checks() {
        q8();
    }
    #[test]
    fn q9_checks() {
        q9();
    }
    #[test]
    fn q10_checks() {
        q10();
    }

    // behaviour the header promises
    #[test]
    fn kadane_keeps_one_element_when_all_are_negative() {
        assert_eq!(kadane(&[-3, -1, -2]).0, -1);
        assert_eq!(max_circular(&[5, -3, 5]), 10);
    }
    #[test]
    fn merging_sorts_first() {
        let got = merge_intervals(vec![(8, 10), (1, 3), (15, 18), (2, 6)]);
        assert_eq!(got, vec![(1, 6), (8, 10), (15, 18)]);
    }
}
