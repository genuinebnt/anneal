//! RECIPE 4708 (interview): DP on grids and triangles: Unique Paths, Minimum Path Sum, Maximal Square, Triangle, Perfect Squares.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; walking a grid row by row when each cell needs only its upper and left neighbours.   Run: cargo run --release --example dp_grid_questions
//! COMMON USES: phone screens and on-sites, path counting, image regions, game boards.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q9. Unique Paths I and II and Minimum Path Sum (grid DP). [Medium] [asked: very common]
//! Q10. Maximal Square. [Medium] [asked: common]
//! Q20. Triangle and Perfect Squares. [Medium] [asked: common]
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
//! Question 9 implements tabulation, memoisation with a `HashMap`, memoisation with a
//! `Vec<Option<_>>` and a space-optimised rolling array, and asserts they all agree.
//!
//! DP RECIPE (say it out loud in the interview): (1) define the STATE in words ("best[i] = ... using the first i items"),
//! (2) write the TRANSITION, (3) base cases, (4) iteration ORDER (which neighbours must be ready), (5) the answer cell,
//! (6) optimise space only after it is correct (a row depends only on the previous row -> keep one or two rows).

use std::collections::HashMap;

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
/// Q9. UNIQUE PATHS I (m x n grid, move right/down), UNIQUE PATHS II (with obstacles) and MINIMUM PATH SUM.
///   3x7 -> 28;   obstacle grid [[0,0,0],[0,1,0],[0,0,0]] -> 2;   cost [[1,3,1],[1,5,1],[4,2,1]] -> 7
///
/// APPROACH. Brute force: recursion right/down, exponential. DP state `dp[r][c]` = paths (or min cost) to reach the
/// cell = top + left. Row r depends only on row r-1 so ONE ROW suffices: update in place left to right (`dp[c] += dp[c-1]`
/// where `dp[c]` still holds the cell above). O(mn) time, O(n) space. Unobstructed count is also the closed form
/// C(m+n-2, m-1). Memoisation variants (`Vec<Vec<Option<_>>>` and `HashMap`) are shown for paths I and agree.
/// RUST. First row/column bases: seed the row with 1s (or handle `c == 0` separately to avoid `c - 1` underflow on
/// `usize`). Counts overflow `u64` for large grids: say so, or use `u128`/modulo.
/// INTERVIEWER IS TESTING: obstacle in the start/end cell, 1 x n grids, and in-place row reuse.
fn unique_paths(m: usize, n: usize) -> u64 {
    let mut dp = vec![1u64; n];
    for _ in 1..m {
        for c in 1..n {
            dp[c] += dp[c - 1];
        }
    }
    dp[n - 1]
}
fn unique_paths_memo(r: usize, c: usize, memo: &mut Vec<Vec<Option<u64>>>) -> u64 {
    if r == 0 || c == 0 {
        return 1;
    }
    if let Some(v) = memo[r][c] {
        return v;
    }
    let v = unique_paths_memo(r - 1, c, memo) + unique_paths_memo(r, c - 1, memo);
    memo[r][c] = Some(v);
    v
}
fn unique_paths_hash(r: usize, c: usize, memo: &mut HashMap<(usize, usize), u64>) -> u64 {
    if r == 0 || c == 0 {
        return 1;
    }
    if let Some(&v) = memo.get(&(r, c)) {
        return v;
    }
    let v = unique_paths_hash(r - 1, c, memo) + unique_paths_hash(r, c - 1, memo);
    memo.insert((r, c), v);
    v
}
fn unique_paths_obstacles(g: &[Vec<u8>]) -> u64 {
    let n = g[0].len();
    let mut dp = vec![0u64; n];
    dp[0] = 1;
    for row in g {
        for c in 0..n {
            if row[c] == 1 {
                dp[c] = 0;
            } else if c > 0 {
                dp[c] += dp[c - 1];
            }
        }
    }
    dp[n - 1]
}
fn paths_brute(g: &[Vec<u8>], r: usize, c: usize) -> u64 {
    if g[r][c] == 1 {
        return 0;
    }
    if r == g.len() - 1 && c == g[0].len() - 1 {
        return 1;
    }
    let down = if r + 1 < g.len() {
        paths_brute(g, r + 1, c)
    } else {
        0
    };
    let right = if c + 1 < g[0].len() {
        paths_brute(g, r, c + 1)
    } else {
        0
    };
    down + right
}
fn min_path_sum(g: &[Vec<u64>]) -> u64 {
    let n = g[0].len();
    let mut dp = vec![u64::MAX; n];
    dp[0] = 0;
    for row in g {
        for c in 0..n {
            let best_prev = if c > 0 { dp[c].min(dp[c - 1]) } else { dp[c] };
            dp[c] = best_prev + row[c];
        }
    }
    dp[n - 1]
}
fn min_path_brute(g: &[Vec<u64>], r: usize, c: usize) -> u64 {
    let (rows, cols) = (g.len(), g[0].len());
    if r == rows - 1 && c == cols - 1 {
        return g[r][c];
    }
    let mut best = u64::MAX;
    if r + 1 < rows {
        best = best.min(min_path_brute(g, r + 1, c));
    }
    if c + 1 < cols {
        best = best.min(min_path_brute(g, r, c + 1));
    }
    g[r][c] + best
}
fn q9() {
    let mut rng = Rng::new(9);
    for _ in 0..CASES {
        let (m, n) = (1 + rng.below(5), 1 + rng.below(5));
        let grid: Vec<Vec<u8>> = (0..m)
            .map(|_| (0..n).map(|_| u8::from(rng.below(4) == 0)).collect())
            .collect();
        assert_eq!(
            unique_paths_obstacles(&grid),
            paths_brute(&grid, 0, 0),
            "{grid:?}"
        );
        let free = vec![vec![0u8; n]; m];
        let want = paths_brute(&free, 0, 0);
        assert_eq!(unique_paths(m, n), want);
        assert_eq!(
            unique_paths_memo(m - 1, n - 1, &mut vec![vec![None; n]; m]),
            want
        );
        assert_eq!(unique_paths_hash(m - 1, n - 1, &mut HashMap::new()), want);
        let cost: Vec<Vec<u64>> = (0..m)
            .map(|_| (0..n).map(|_| rng.below(9) as u64).collect())
            .collect();
        assert_eq!(min_path_sum(&cost), min_path_brute(&cost, 0, 0), "{cost:?}");
    }
    assert_eq!(unique_paths(3, 7), 28);
    assert_eq!(
        unique_paths_obstacles(&[vec![0, 0, 0], vec![0, 1, 0], vec![0, 0, 0]]),
        2
    );
    assert_eq!(unique_paths_obstacles(&[vec![1]]), 0);
    assert_eq!(
        min_path_sum(&[vec![1, 3, 1], vec![1, 5, 1], vec![4, 2, 1]]),
        7
    );
}

// ================================================================================================
/// Q10. MAXIMAL SQUARE. In a 0/1 matrix find the area of the largest square of all 1s.
///   [[1,0,1,0,0],[1,0,1,1,1],[1,1,1,1,1],[1,0,0,1,0]] -> 4
///
/// APPROACH. Brute force: every top-left corner and growing size with an all-ones check, O((mn)^2 * min) or better with
/// prefix sums. DP state `dp[r][c]` = side of the largest all-ones square whose BOTTOM-RIGHT corner is (r, c):
/// `min(up, left, up-left) + 1` when the cell is 1, else 0. Answer = max side squared. O(mn) time, O(n) space with one
/// row plus a saved diagonal variable.
/// RUST. The in-place row update must save the old `dp[c]` (the diagonal for the next cell) BEFORE overwriting it: keep
/// `prev_diag` in a local. Use `usize` and index `c - 1` only under `c > 0`.
/// INTERVIEWER IS TESTING: the min-of-three recurrence and why it works (all three neighbours bound the square).
fn maximal_square(g: &[Vec<u8>]) -> usize {
    let n = g[0].len();
    let mut dp = vec![0usize; n + 1]; // dp[c + 1] is column c; dp[0] is a zero sentinel
    let mut best = 0;
    for row in g {
        let mut prev_diag = 0;
        for c in 0..n {
            let up = dp[c + 1];
            dp[c + 1] = if row[c] == 1 {
                1 + up.min(dp[c]).min(prev_diag)
            } else {
                0
            };
            best = best.max(dp[c + 1]);
            prev_diag = up;
        }
    }
    best * best
}
fn q10() {
    let mut rng = Rng::new(10);
    for _ in 0..CASES {
        let (m, n) = (1 + rng.below(6), 1 + rng.below(6));
        let g: Vec<Vec<u8>> = (0..m)
            .map(|_| (0..n).map(|_| u8::from(rng.below(4) != 0)).collect())
            .collect();
        let mut want = 0;
        for r in 0..m {
            for c in 0..n {
                for side in 1..=(m - r).min(n - c) {
                    if (r..r + side).all(|i| (c..c + side).all(|j| g[i][j] == 1)) {
                        want = want.max(side * side);
                    }
                }
            }
        }
        assert_eq!(maximal_square(&g), want, "{g:?}");
    }
    let g = vec![
        vec![1, 0, 1, 0, 0],
        vec![1, 0, 1, 1, 1],
        vec![1, 1, 1, 1, 1],
        vec![1, 0, 0, 1, 0],
    ];
    assert_eq!(maximal_square(&g), 4);
    assert_eq!(maximal_square(&[vec![0]]), 0);
}

// ================================================================================================
/// Q20. TRIANGLE (minimum path sum from the top to the bottom, moving to an adjacent number below) and PERFECT SQUARES
/// (fewest perfect squares summing to n).
///   triangle [[2],[3,4],[6,5,7],[4,1,8,3]] -> 11;   perfect squares: 12 -> 3 (4+4+4), 13 -> 2
///
/// APPROACH. Triangle: brute force over all 2^(rows-1) paths. Bottom-up DP in ONE array: start with the last row, and for
/// each row above `dp[i] = tri[r][i] + min(dp[i], dp[i+1])`. O(cells) time, O(rows) space, no explicit table, and
/// no edge cases at the borders. Perfect squares: `dp[i] = 1 + min(dp[i - s*s])` over squares s*s <= i, O(n sqrt n); or BFS over
/// remainders; or Lagrange's four-square theorem (the answer is at most 4) for an O(sqrt n) check, used as the oracle.
/// RUST. Build the 1-D array by cloning the last row; iterate rows with `(0..len - 1).rev()`. Squares: loop
/// `s` while `s * s <= i` (no floating-point `sqrt`).
/// INTERVIEWER IS TESTING: bottom-up avoids border special cases; knowing the four-square bound shows depth.
fn triangle_min(tri: &[Vec<i64>]) -> i64 {
    let mut dp = tri[tri.len() - 1].clone();
    for r in (0..tri.len() - 1).rev() {
        for i in 0..=r {
            dp[i] = tri[r][i] + dp[i].min(dp[i + 1]);
        }
    }
    dp[0]
}
fn triangle_brute(tri: &[Vec<i64>], r: usize, i: usize) -> i64 {
    if r == tri.len() - 1 {
        tri[r][i]
    } else {
        tri[r][i] + triangle_brute(tri, r + 1, i).min(triangle_brute(tri, r + 1, i + 1))
    }
}
fn num_squares(n: usize) -> usize {
    let mut dp = vec![usize::MAX; n + 1];
    dp[0] = 0;
    for i in 1..=n {
        let mut s = 1;
        while s * s <= i {
            dp[i] = dp[i].min(dp[i - s * s] + 1);
            s += 1;
        }
    }
    dp[n]
}
fn squares_can(n: usize, k: usize) -> bool {
    if k == 0 {
        return n == 0;
    }
    let mut s = 1;
    while s * s <= n {
        if squares_can(n - s * s, k - 1) {
            return true;
        }
        s += 1;
    }
    false
}
fn q20() {
    let mut rng = Rng::new(20);
    for _ in 0..CASES {
        let rows = 1 + rng.below(6);
        let tri: Vec<Vec<i64>> = (0..rows).map(|r| rng.vec(r + 1, -9, 9)).collect();
        assert_eq!(triangle_min(&tri), triangle_brute(&tri, 0, 0), "{tri:?}");
    }
    for n in 1..=80 {
        let want = (1..=4).find(|&k| squares_can(n, k)).unwrap();
        assert_eq!(num_squares(n), want, "n={n}");
    }
    assert_eq!(
        triangle_min(&[vec![2], vec![3, 4], vec![6, 5, 7], vec![4, 1, 8, 3]]),
        11
    );
    assert_eq!((num_squares(12), num_squares(13)), (3, 2));
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q9", q9), ("Q10", q10), ("Q20", q20)];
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
    fn q9_checks() {
        q9();
    }
    #[test]
    fn q10_checks() {
        q10();
    }
    #[test]
    fn q20_checks() {
        q20();
    }

    // behaviour the header promises
    #[test]
    fn grid_dp_on_the_classic_inputs() {
        assert_eq!(unique_paths(3, 7), 28);
        assert_eq!(unique_paths_obstacles(&[vec![1, 0], vec![0, 0]]), 0); // blocked start
        assert_eq!(maximal_square(&[vec![1, 1], vec![1, 1]]), 4);
        assert_eq!(num_squares(1), 1);
    }
}
