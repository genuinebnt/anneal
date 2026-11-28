//! RECIPE 4709 (interview): DP as a state machine: stock with cooldown, Jump Game I and II, Maximum Product Subarray as a table.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; naming the few states a day or an index can be in, and when greedy beats the table.   Run: cargo run --release --example dp_state_machine_questions
//! COMMON USES: phone screens and on-sites, trading rules, reachability, signed products.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q13. Best Time to Buy and Sell Stock with Cooldown (state machine). [Medium] [asked: common]
//! Q14. Jump Game I and II. [Medium] [asked: very common]
//! Q15. Maximum Product Subarray as a DP table. [Medium] [asked: common]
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
//! DP RECIPE (say it out loud in the interview): (1) define the STATE in words ("best[i] = ... using the first i items"),
//! (2) write the TRANSITION, (3) base cases, (4) iteration ORDER (which neighbours must be ready), (5) the answer cell,
//! (6) optimise space only after it is correct (a row depends only on the previous row -> keep one or two rows).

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
const INF: usize = usize::MAX;

// ================================================================================================
/// Q13. BEST TIME TO BUY AND SELL STOCK WITH COOLDOWN. Unlimited transactions, but after selling you must wait one day.
///   [1,2,3,0,2] -> 3 (buy, sell, cooldown, buy, sell)
///
/// APPROACH. Brute force: recursion over (day, holding). STATE MACHINE DP with three states per day: `hold` (own a
/// share), `sold` (just sold today), `rest` (own nothing, free to buy). Transitions: `hold' = max(hold, rest - p)`,
/// `sold' = hold + p`, `rest' = max(rest, sold)`. Answer = max(sold, rest) on the last day. O(n) time, O(1) space.
/// Pattern: model "what am I allowed to do next" as states, one variable per state.
/// RUST. Initialise `hold` to a large negative sentinel (`i64::MIN / 2`) so subtracting a price cannot overflow; tuple
/// assignment `(hold, sold, rest) = (...)` updates all three from OLD values at once.
/// INTERVIEWER IS TESTING: drawing the state diagram first; using old values for all updates.
fn stock_cooldown(p: &[i64]) -> i64 {
    let (mut hold, mut sold, mut rest) = (i64::MIN / 2, 0i64, 0i64);
    for &x in p {
        (hold, sold, rest) = (hold.max(rest - x), hold + x, rest.max(sold));
    }
    sold.max(rest)
}
fn stock_cooldown_brute(p: &[i64], i: usize, holding: bool) -> i64 {
    if i >= p.len() {
        return 0;
    }
    let skip = stock_cooldown_brute(p, i + 1, holding);
    if holding {
        skip.max(p[i] + stock_cooldown_brute(p, i + 2, false))
    } else {
        skip.max(-p[i] + stock_cooldown_brute(p, i + 1, true))
    }
}
fn q13() {
    let mut rng = Rng::new(13);
    for _ in 0..CASES {
        let n = rng.below(11);
        let p = rng.vec(n, 0, 9);
        assert_eq!(
            stock_cooldown(&p),
            stock_cooldown_brute(&p, 0, false),
            "{p:?}"
        );
    }
    assert_eq!(stock_cooldown(&[1, 2, 3, 0, 2]), 3);
    assert_eq!(stock_cooldown(&[1]), 0);
}

// ================================================================================================
/// Q14. JUMP GAME I (can you reach the last index; `nums[i]` = max jump length) and II (minimum number of jumps).
///   [2,3,1,1,4] -> true, 2 jumps;   [3,2,1,0,4] -> false
///
/// APPROACH. Brute force / DP: `reach[i] = any j < i reachable with j + nums[j] >= i` (min jumps: `dp[i] = min dp[j] + 1`),
/// O(n^2). GREEDY O(n): track the FARTHEST index reachable; if the scan index passes it, you are stuck (I). For II treat
/// it as BFS LEVELS: the current level ends at `cur_end`; when the scan reaches `cur_end` you must jump once more and
/// the next level ends at the farthest reach seen. O(n) time, O(1) space.
/// RUST. `i + nums[i]` as `usize` cannot go negative so no underflow, but ensure the loop stops at `n - 1`
/// for II (we never need to jump from the last index). Return `Option<usize>` for the unreachable case.
/// INTERVIEWER IS TESTING: can you justify the greedy (farthest reach is monotone) and the level boundary in II.
fn can_jump(nums: &[usize]) -> bool {
    let mut far = 0;
    for (i, &x) in nums.iter().enumerate() {
        if i > far {
            return false;
        }
        far = far.max(i + x);
    }
    true
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn min_jumps(nums: &[usize]) -> Option<usize> {
    let n = nums.len();
    if n == 1 {
        return Some(0);
    }
    let (mut jumps, mut cur_end, mut far) = (0, 0, 0);
    for i in 0..n - 1 {
        far = far.max(i + nums[i]);
        if i == cur_end {
            if far <= i {
                return None;
            }
            jumps += 1;
            cur_end = far;
            if cur_end >= n - 1 {
                return Some(jumps);
            }
        }
    }
    None
}
fn min_jumps_dp(nums: &[usize]) -> Option<usize> {
    let n = nums.len();
    let mut dp = vec![INF; n];
    dp[0] = 0;
    for i in 1..n {
        for j in 0..i {
            if dp[j] != INF && j + nums[j] >= i {
                dp[i] = dp[i].min(dp[j] + 1);
            }
        }
    }
    (dp[n - 1] != INF).then_some(dp[n - 1])
}
fn q14() {
    let mut rng = Rng::new(14);
    for _ in 0..CASES {
        let n = 1 + rng.below(10);
        let v: Vec<usize> = (0..n).map(|_| rng.below(4)).collect();
        let want = min_jumps_dp(&v);
        assert_eq!(min_jumps(&v), want, "{v:?}");
        assert_eq!(can_jump(&v), want.is_some(), "{v:?}");
    }
    assert!(can_jump(&[2, 3, 1, 1, 4]));
    assert!(!can_jump(&[3, 2, 1, 0, 4]));
    assert_eq!(min_jumps(&[2, 3, 1, 1, 4]), Some(2));
    assert_eq!(min_jumps(&[0]), Some(0));
}

// ================================================================================================
/// Q15. MAXIMUM PRODUCT SUBARRAY as a DP TABLE (compare with the rolling-variable version in the arrays recipe).
///   [2,3,-2,4] -> 6;   [-2,3,-4] -> 24
///
/// APPROACH. State per index: `mx[i]` and `mn[i]` = max and min product of a subarray ENDING at i. Because multiplying by a
/// negative swaps max and min, each needs both predecessors: `mx[i] = max(x, x*mx[i-1], x*mn[i-1])`, `mn[i] = min(...)`.
/// Answer = max over `mx`. O(n) time and space as written; keep only the last pair for O(1). Brute force: O(n^2).
/// RUST. Tables of `i64` initialised from the first element; do not start `mx` at 0 (an all-negative single element would
/// be wrong). Overflow is possible for long inputs, mention `checked_mul` or `i128`.
/// INTERVIEWER IS TESTING: why a single table fails and zeros restart the run.
fn max_product_table(nums: &[i64]) -> i64 {
    let n = nums.len();
    let (mut mx, mut mn) = (vec![nums[0]; n], vec![nums[0]; n]);
    for i in 1..n {
        let (a, b) = (nums[i] * mx[i - 1], nums[i] * mn[i - 1]);
        mx[i] = nums[i].max(a).max(b);
        mn[i] = nums[i].min(a).min(b);
    }
    *mx.iter().max().unwrap()
}
fn q15() {
    let mut rng = Rng::new(15);
    for _ in 0..CASES {
        let n = 1 + rng.below(9);
        let v = rng.vec(n, -3, 3);
        let mut want = i64::MIN;
        for l in 0..n {
            for r in l + 1..=n {
                want = want.max(v[l..r].iter().product());
            }
        }
        assert_eq!(max_product_table(&v), want, "{v:?}");
    }
    assert_eq!(max_product_table(&[2, 3, -2, 4]), 6);
    assert_eq!(max_product_table(&[-2, 3, -4]), 24);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q13", q13), ("Q14", q14), ("Q15", q15)];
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
    fn q13_checks() {
        q13();
    }
    #[test]
    fn q14_checks() {
        q14();
    }
    #[test]
    fn q15_checks() {
        q15();
    }

    // behaviour the header promises
    #[test]
    fn state_machines_on_the_classic_inputs() {
        assert_eq!(stock_cooldown(&[1, 2, 3, 0, 2]), 3);
        assert!(!can_jump(&[3, 2, 1, 0, 4]));
        assert_eq!(min_jumps(&[2, 3, 1, 1, 4]), Some(2));
        assert_eq!(max_product_table(&[-2, 0, -1]), 0);
    }
}
