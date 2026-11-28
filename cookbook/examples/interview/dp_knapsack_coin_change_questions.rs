//! RECIPE 4706 (interview): coin change and knapsack: fewest coins, number of ways, 0/1 knapsack, partition equal subset sum, target sum.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; choosing items under a budget, and knowing when the loop order counts combinations.   Run: cargo run --release --example dp_knapsack_coin_change_questions
//! COMMON USES: phone screens and on-sites, making change, packing and budgeting, subset-sum checks.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q3. Coin Change (fewest coins) and Coin Change II (number of ways: combinations vs permutations). [Medium] [asked: very common]
//! Q11. 0/1 Knapsack, Partition Equal Subset Sum and Target Sum. [Medium] [asked: very common]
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
//! Questions 3 and 11 each implement tabulation, memoisation with a `HashMap`, memoisation with a
//! `Vec<Option<_>>` and a space-optimised rolling array, and assert they all agree.
//!
//! DP RECIPE (say it out loud in the interview): (1) define the STATE in words ("best[i] = ... using the first i items"),
//! (2) write the TRANSITION, (3) base cases, (4) iteration ORDER (which neighbours must be ready), (5) the answer cell,
//! (6) optimise space only after it is correct (a row depends only on the previous row -> keep one or two rows).

use std::collections::{HashMap, VecDeque};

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
/// Q3. COIN CHANGE (fewest coins to make `amount`, -1/None if impossible) and COIN CHANGE II (number of COMBINATIONS).
///   coins [1,2,5], amount 11 -> 3 coins;   coins [2], amount 3 -> impossible;   ways(5, [1,2,5]) -> 4
///
/// APPROACH. Brute force: try every coin at every step, exponential. DP state `dp[a]` = fewest coins for amount a:
/// `dp[a] = 1 + min(dp[a - c])` over coins c <= a; O(amount * coins) time, O(amount) space. (BFS over amounts is an
/// equivalent shortest-path view and is used as the oracle.) Ways: `dp[a] += dp[a - c]` with the COIN loop OUTSIDE and the amount loop inside, so each
/// multiset is counted once; swapping the loops counts ORDERED sequences (permutations), the classic bug.
/// Tabulation, `HashMap` memo, `Vec<Option<_>>` memo all given for the min version and asserted equal.
/// RUST. Use `usize::MAX` as "impossible" and test before adding 1 (no overflow); count ways in `u64`.
/// INTERVIEWER IS TESTING: the infinity sentinel, amount 0 -> 0, and combinations vs permutations.
const INF: usize = usize::MAX;
fn coin_min_tab(coins: &[usize], amount: usize) -> Option<usize> {
    let mut dp = vec![INF; amount + 1];
    dp[0] = 0;
    for a in 1..=amount {
        for &c in coins {
            if c <= a && dp[a - c] != INF {
                dp[a] = dp[a].min(dp[a - c] + 1);
            }
        }
    }
    (dp[amount] != INF).then_some(dp[amount])
}
fn coin_min_memo_hash(coins: &[usize], a: usize, memo: &mut HashMap<usize, usize>) -> usize {
    if a == 0 {
        return 0;
    }
    if let Some(&v) = memo.get(&a) {
        return v;
    }
    let mut best = INF;
    for &c in coins {
        if c <= a {
            let sub = coin_min_memo_hash(coins, a - c, memo);
            if sub != INF {
                best = best.min(sub + 1);
            }
        }
    }
    memo.insert(a, best);
    best
}
fn coin_min_memo_vec(coins: &[usize], a: usize, memo: &mut Vec<Option<usize>>) -> usize {
    if a == 0 {
        return 0;
    }
    if let Some(v) = memo[a] {
        return v;
    }
    let mut best = INF;
    for &c in coins {
        if c <= a {
            let sub = coin_min_memo_vec(coins, a - c, memo);
            if sub != INF {
                best = best.min(sub + 1);
            }
        }
    }
    memo[a] = Some(best);
    best
}
fn coin_min_bfs(coins: &[usize], amount: usize) -> Option<usize> {
    let mut dist = vec![INF; amount + 1];
    dist[0] = 0;
    let mut q = VecDeque::from([0usize]);
    while let Some(a) = q.pop_front() {
        for &c in coins {
            if a + c <= amount && dist[a + c] == INF {
                dist[a + c] = dist[a] + 1;
                q.push_back(a + c);
            }
        }
    }
    (dist[amount] != INF).then_some(dist[amount])
}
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
fn coin_ordered_ways(coins: &[usize], amount: usize) -> u64 {
    let mut dp = vec![0u64; amount + 1];
    dp[0] = 1;
    for a in 1..=amount {
        for &c in coins {
            if c <= a {
                dp[a] += dp[a - c];
            }
        }
    }
    dp[amount]
}
fn coin_ways_brute(coins: &[usize], i: usize, rem: usize) -> u64 {
    if rem == 0 {
        return 1;
    }
    if i == coins.len() {
        return 0;
    }
    coin_ways_brute(coins, i + 1, rem)
        + if coins[i] <= rem {
            coin_ways_brute(coins, i, rem - coins[i])
        } else {
            0
        }
}
fn q3() {
    let mut rng = Rng::new(3);
    for _ in 0..CASES {
        let mut coins: Vec<usize> = (0..1 + rng.below(3)).map(|_| 1 + rng.below(6)).collect();
        coins.sort_unstable();
        coins.dedup();
        let amount = rng.below(25);
        let want = coin_min_bfs(&coins, amount);
        assert_eq!(coin_min_tab(&coins, amount), want, "{coins:?} {amount}");
        let h = coin_min_memo_hash(&coins, amount, &mut HashMap::new());
        let v = coin_min_memo_vec(&coins, amount, &mut vec![None; amount + 1]);
        assert_eq!((h != INF).then_some(h), want);
        assert_eq!(h, v);
        assert_eq!(
            coin_ways(&coins, amount),
            coin_ways_brute(&coins, 0, amount),
            "{coins:?} {amount}"
        );
    }
    assert_eq!(coin_min_tab(&[1, 2, 5], 11), Some(3));
    assert_eq!(coin_min_tab(&[2], 3), None);
    assert_eq!(coin_min_tab(&[1], 0), Some(0));
    assert_eq!(coin_ways(&[1, 2, 5], 5), 4);
    assert_eq!(coin_ways(&[1, 2], 3), 2);
    assert_eq!(coin_ordered_ways(&[1, 2], 3), 3); // 1+1+1, 1+2, 2+1: ordered sequences, a different question
}

// ================================================================================================
/// Q11. 0/1 KNAPSACK, PARTITION EQUAL SUBSET SUM and TARGET SUM.
///   knapsack weights [1,3,4,5] values [1,4,5,7] cap 7 -> 9;   partition [1,5,11,5] -> true;
///   target sum nums [1,1,1,1,1] target 3 -> 5 (assign + or - to each number)
///
/// APPROACH. Brute force: all subsets / all sign assignments, O(2^n). Knapsack DP state `dp[w]` = best value with capacity
/// w using items so far: `dp[w] = max(dp[w], dp[w - wt] + val)`. In 2-D `dp[i][w]` it is the textbook table; in 1-D the
/// capacity loop MUST run DOWNWARDS so each item is used at most once (upwards = unbounded knapsack, a different problem).
/// Partition: it is a subset-sum feasibility question, target = total / 2 (odd total -> false), as a boolean knapsack.
/// Target sum: with P the sum of the + group, `P - (S - P) = t` so `P = (S + t) / 2`: count subsets with sum P (0/1 knapsack
/// counting), after checking `|t| <= S` and parity. O(n * cap) time, O(cap) space. Tabulation 2-D, memoisation (Vec<Option>
/// and HashMap) and the rolling 1-D version are all asserted equal for knapsack.
/// RUST. Descending loop `(wt..=cap).rev()`; guard `wt > cap` (empty range is fine). `dp[w - wt]` cannot underflow because
/// the range starts at `wt`. Zero-valued items in Target Sum: the descending loop correctly doubles the count.
/// INTERVIEWER IS TESTING: the reverse loop direction and the reduction of Target Sum to subset-sum counting.
fn knap_1d(wt: &[usize], val: &[u64], cap: usize) -> u64 {
    let mut dp = vec![0u64; cap + 1];
    for i in 0..wt.len() {
        for w in (wt[i]..=cap).rev() {
            dp[w] = dp[w].max(dp[w - wt[i]] + val[i]);
        }
    }
    dp[cap]
}
fn knap_2d(wt: &[usize], val: &[u64], cap: usize) -> u64 {
    let mut dp = vec![vec![0u64; cap + 1]; wt.len() + 1];
    for i in 1..=wt.len() {
        for w in 0..=cap {
            dp[i][w] = dp[i - 1][w];
            if w >= wt[i - 1] {
                dp[i][w] = dp[i][w].max(dp[i - 1][w - wt[i - 1]] + val[i - 1]);
            }
        }
    }
    dp[wt.len()][cap]
}
fn knap_memo_vec(
    i: usize,
    cap: usize,
    wt: &[usize],
    val: &[u64],
    memo: &mut Vec<Vec<Option<u64>>>,
) -> u64 {
    if i == wt.len() {
        return 0;
    }
    if let Some(v) = memo[i][cap] {
        return v;
    }
    let mut best = knap_memo_vec(i + 1, cap, wt, val, memo);
    if wt[i] <= cap {
        best = best.max(val[i] + knap_memo_vec(i + 1, cap - wt[i], wt, val, memo));
    }
    memo[i][cap] = Some(best);
    best
}
fn knap_memo_hash(
    i: usize,
    cap: usize,
    wt: &[usize],
    val: &[u64],
    memo: &mut HashMap<(usize, usize), u64>,
) -> u64 {
    if i == wt.len() {
        return 0;
    }
    if let Some(&v) = memo.get(&(i, cap)) {
        return v;
    }
    let mut best = knap_memo_hash(i + 1, cap, wt, val, memo);
    if wt[i] <= cap {
        best = best.max(val[i] + knap_memo_hash(i + 1, cap - wt[i], wt, val, memo));
    }
    memo.insert((i, cap), best);
    best
}
fn can_partition(nums: &[usize]) -> bool {
    let total: usize = nums.iter().sum();
    if total % 2 == 1 {
        return false;
    }
    let half = total / 2;
    let mut reach = vec![false; half + 1];
    reach[0] = true;
    for &x in nums {
        for s in (x..=half).rev() {
            reach[s] |= reach[s - x];
        }
    }
    reach[half]
}
fn target_sum(nums: &[usize], t: i64) -> u64 {
    let total: i64 = nums.iter().sum::<usize>() as i64;
    if t.abs() > total || (total + t) % 2 != 0 {
        return 0;
    }
    let p = ((total + t) / 2) as usize;
    let mut dp = vec![0u64; p + 1];
    dp[0] = 1;
    for &x in nums {
        for s in (x..=p).rev() {
            dp[s] += dp[s - x];
        }
    }
    dp[p]
}
fn q11() {
    let mut rng = Rng::new(11);
    for _ in 0..CASES {
        let n = rng.below(9);
        let wt: Vec<usize> = (0..n).map(|_| 1 + rng.below(6)).collect();
        let val: Vec<u64> = (0..n).map(|_| rng.below(10) as u64).collect();
        let cap = rng.below(15);
        let mut want = 0;
        for mask in 0u32..1 << n {
            let w: usize = (0..n).filter(|&i| mask >> i & 1 == 1).map(|i| wt[i]).sum();
            if w <= cap {
                want = want.max(
                    (0..n)
                        .filter(|&i| mask >> i & 1 == 1)
                        .map(|i| val[i])
                        .sum::<u64>(),
                );
            }
        }
        assert_eq!(knap_1d(&wt, &val, cap), want, "{wt:?} {val:?} {cap}");
        assert_eq!(knap_2d(&wt, &val, cap), want);
        assert_eq!(
            knap_memo_vec(0, cap, &wt, &val, &mut vec![vec![None; cap + 1]; n]),
            want
        );
        assert_eq!(knap_memo_hash(0, cap, &wt, &val, &mut HashMap::new()), want);
        let nums: Vec<usize> = (0..n).map(|_| rng.below(8)).collect();
        let total: usize = nums.iter().sum();
        let can = (0u32..1 << n).any(|m| {
            2 * (0..n)
                .filter(|&i| m >> i & 1 == 1)
                .map(|i| nums[i])
                .sum::<usize>()
                == total
        });
        assert_eq!(can_partition(&nums), can, "{nums:?}");
        let t = rng.int(-12, 12);
        let ways = (0u32..1 << n)
            .filter(|&m| {
                (0..n)
                    .map(|i| {
                        if m >> i & 1 == 1 {
                            nums[i] as i64
                        } else {
                            -(nums[i] as i64)
                        }
                    })
                    .sum::<i64>()
                    == t
            })
            .count() as u64;
        assert_eq!(target_sum(&nums, t), ways, "{nums:?} {t}");
    }
    assert_eq!(knap_1d(&[1, 3, 4, 5], &[1, 4, 5, 7], 7), 9);
    assert!(can_partition(&[1, 5, 11, 5]));
    assert!(!can_partition(&[1, 2, 3, 5]));
    assert_eq!(target_sum(&[1, 1, 1, 1, 1], 3), 5);
    assert_eq!(target_sum(&[0, 0, 1], 1), 4);
}

fn main() {
    let qs: [(&str, fn()); 2] = [("Q3", q3), ("Q11", q11)];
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
    fn q3_checks() {
        q3();
    }
    #[test]
    fn q11_checks() {
        q11();
    }

    // behaviour the header promises
    #[test]
    fn coin_change_counts_combinations_not_orders() {
        assert_eq!(coin_min_tab(&[2], 3), None);
        assert_eq!(coin_ways(&[1, 2, 5], 5), 4);
        assert_eq!(coin_ordered_ways(&[1, 2], 3), 3); // 1+1+1, 1+2, 2+1
    }
    #[test]
    fn subset_sums_on_the_classic_inputs() {
        assert!(can_partition(&[1, 5, 11, 5]));
        assert!(!can_partition(&[1, 2, 3, 5]));
        assert_eq!(target_sum(&[1, 1, 1, 1, 1], 3), 5);
    }
}
