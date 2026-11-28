//! RECIPE 4713 (interview): constraint search: N-Queens with bitmasks, a Sudoku solver, partition into k equal subsets.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; pruning a big search with bitmasks and by trying the most constrained choice first.   Run: cargo run --release --example backtracking_constraint_questions
//! COMMON USES: on-sites, puzzle solvers, scheduling and packing, constraint solving.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q26. N-Queens (count with bitmasks, and boards). [Hard] [asked: common]
//! Q28. Sudoku Solver (bitmasks + minimum remaining values). [Hard] [asked: common]
//! Q29. Partition to K Equal Sum Subsets. [Medium] [asked: common]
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
//! a brute-force oracle with 2000 seeded xorshift cases plus edge cases (fewer for the heavyweight sudoku), and what
//! the interviewer is really testing.
//!
//! BACKTRACKING RECIPE: CHOOSE (push), EXPLORE (recurse), UNCHOOSE (pop); prune early; dedupe duplicates by sorting
//! and skipping equal siblings (`j > start && v[j] == v[j - 1]`), never by hashing results.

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
/// Q26. N-QUEENS. Place n queens on an n x n board so none attack each other. Count the solutions; return the boards.
///   n = 4 -> 2 solutions;   n = 8 -> 92;   boards use 'Q' and '.'
///
/// APPROACH. Brute force: all n^n placements, or n! permutations (one queen per row and column) then a diagonal check. Backtracking row
/// by row with three attack sets: columns, "/" diagonals (`row + col`) and "\" diagonals (`row - col + n - 1`). BITMASK version: three
/// integers `cols`, `d1`, `d2` where the diagonals shift one bit per row; `avail = !(cols | d1 | d2) & full`, iterate set bits
/// with `bit = avail & -avail` (lowest set bit). Same O(n!) worst case but a tiny constant, fast enough for n = 14 in
/// milliseconds. Symmetry (mirror the first row) halves the work.
/// RUST. `avail & avail.wrapping_neg()` isolates the lowest set bit; `avail ^= bit` clears it. Mask with `full` after every left
/// shift so bits do not leak past column n - 1. Boards: remember the column per row and render at the leaf.
/// INTERVIEWER IS TESTING: the diagonal indexing formulas (or bit shifting), and unchoose symmetry.
fn count_queens(n: usize) -> u64 {
    #[allow(clippy::manual_isolate_lowest_one)] // `x & x.wrapping_neg()` is the trick the question teaches
    fn go(full: u32, cols: u32, d1: u32, d2: u32) -> u64 {
        if cols == full {
            return 1;
        }
        let mut avail = full & !(cols | d1 | d2);
        let mut count = 0;
        while avail != 0 {
            let bit = avail & avail.wrapping_neg();
            avail ^= bit;
            count += go(full, cols | bit, ((d1 | bit) << 1) & full, (d2 | bit) >> 1);
        }
        count
    }
    go((1u32 << n) - 1, 0, 0, 0)
}
fn solve_queens(n: usize) -> Vec<Vec<String>> {
    fn go(
        row: usize,
        n: usize,
        cols: &mut Vec<usize>,
        used: &mut [Vec<bool>; 3],
        out: &mut Vec<Vec<String>>,
    ) {
        if row == n {
            out.push(
                cols.iter()
                    .map(|&c| (0..n).map(|j| if j == c { 'Q' } else { '.' }).collect())
                    .collect(),
            );
            return;
        }
        for c in 0..n {
            let (a, d) = (row + c, row + n - 1 - c);
            if used[0][c] || used[1][a] || used[2][d] {
                continue;
            }
            used[0][c] = true;
            used[1][a] = true;
            used[2][d] = true;
            cols.push(c);
            go(row + 1, n, cols, used, out);
            cols.pop();
            used[0][c] = false;
            used[1][a] = false;
            used[2][d] = false;
        }
    }
    let mut out = vec![];
    go(
        0,
        n,
        &mut vec![],
        &mut [vec![false; n], vec![false; 2 * n], vec![false; 2 * n]],
        &mut out,
    );
    out
}
fn queens_perm_oracle(n: usize) -> u64 {
    fn go(k: usize, p: &mut Vec<usize>, count: &mut u64) {
        if k == p.len() {
            *count += 1;
            return;
        }
        for i in k..p.len() {
            p.swap(k, i);
            if (0..k).all(|r| p[r].abs_diff(p[k]) != k - r) {
                go(k + 1, p, count);
            }
            p.swap(k, i);
        }
    }
    let mut count = 0;
    go(0, &mut (0..n).collect(), &mut count);
    count
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn q26() {
    let known = [1u64, 1, 0, 0, 2, 10, 4, 40, 92, 352, 724];
    for n in 0..=10 {
        assert_eq!(count_queens(n), known[n], "n={n}");
    }
    for n in 1..=8 {
        assert_eq!(count_queens(n), queens_perm_oracle(n), "n={n}");
        assert_eq!(solve_queens(n).len() as u64, count_queens(n));
    }
    for board in solve_queens(6) {
        assert_eq!(
            board.iter().map(|r| r.matches('Q').count()).sum::<usize>(),
            6
        );
    }
    assert_eq!(
        solve_queens(4),
        vec![
            vec![".Q..", "...Q", "Q...", "..Q."],
            vec!["..Q.", "Q...", "...Q", ".Q.."]
        ]
    );
}

// ================================================================================================
/// Q28. SUDOKU SOLVER. Fill the 9 x 9 board so every row, column and 3 x 3 box contains 1..9 once.
///   input is an 81-char string with '.' for blanks; the solver fills it in place.
///
/// APPROACH. Naive backtracking tries digits cell by cell (can take millions of steps on hard puzzles). Improvements: keep three
/// arrays of 9 BITMASKS (used digits per row, column, box) so "is d allowed?" is one AND; and MRV (minimum remaining values):
/// each step pick the empty cell with the fewest candidates, which detects dead ends (0 candidates) immediately and
/// often forces moves (1 candidate). Typical puzzles then solve in well under a millisecond. Complexity is exponential in
/// the worst case; the technique is constraint propagation + search.
/// RUST. Keep solver state in a struct with `&mut self` methods; `u16` masks with bit d (1..=9) set; candidate count is
/// `9 - used.count_ones()`; `box = r / 3 * 3 + c / 3`. Place and unplace by toggling the same bits (CHOOSE / UNCHOOSE).
/// INTERVIEWER IS TESTING: constant-time validity checks and a smarter cell order than row-major.
struct Sudoku {
    b: [[u8; 9]; 9],
    rows: [u16; 9],
    cols: [u16; 9],
    boxes: [u16; 9],
}
impl Sudoku {
    fn parse(s: &str) -> Option<Sudoku> {
        if s.len() != 81 {
            return None;
        }
        let mut sd = Sudoku {
            b: [[0; 9]; 9],
            rows: [0; 9],
            cols: [0; 9],
            boxes: [0; 9],
        };
        for (i, ch) in s.bytes().enumerate() {
            let (r, c) = (i / 9, i % 9);
            let d = if ch == b'.' {
                0
            } else {
                ch.checked_sub(b'0').filter(|d| (1..=9).contains(d))?
            };
            if d != 0 {
                if sd.used(r, c) >> d & 1 == 1 {
                    return None; // given digits already conflict
                }
                sd.set(r, c, d);
            }
        }
        Some(sd)
    }
    fn used(&self, r: usize, c: usize) -> u16 {
        self.rows[r] | self.cols[c] | self.boxes[r / 3 * 3 + c / 3]
    }
    fn set(&mut self, r: usize, c: usize, d: u8) {
        self.b[r][c] = d;
        self.rows[r] |= 1 << d;
        self.cols[c] |= 1 << d;
        self.boxes[r / 3 * 3 + c / 3] |= 1 << d;
    }
    fn clear(&mut self, r: usize, c: usize) {
        let d = self.b[r][c];
        self.b[r][c] = 0;
        self.rows[r] &= !(1 << d);
        self.cols[c] &= !(1 << d);
        self.boxes[r / 3 * 3 + c / 3] &= !(1 << d);
    }
    fn solve(&mut self) -> bool {
        let mut best: Option<(usize, usize)> = None;
        let mut best_count = 10;
        for r in 0..9 {
            for c in 0..9 {
                if self.b[r][c] == 0 {
                    let count = 9 - self.used(r, c).count_ones();
                    if count < best_count {
                        (best, best_count) = (Some((r, c)), count);
                    }
                }
            }
        }
        let Some((r, c)) = best else { return true };
        if best_count == 0 {
            return false;
        }
        let used = self.used(r, c);
        for d in 1..=9u8 {
            if used >> d & 1 == 0 {
                self.set(r, c, d); // choose
                if self.solve() {
                    return true; // explore
                }
                self.clear(r, c); // unchoose
            }
        }
        false
    }
    fn is_solved(&self) -> bool {
        let full = 0b11_1111_1110u16;
        (0..9).all(|i| self.rows[i] == full && self.cols[i] == full && self.boxes[i] == full)
            && (0..9).all(|r| (0..9).all(|c| self.b[r][c] != 0))
    }
}
fn q28() {
    let hard = "8..........36......7..9.2...5...7.......457.....1...3...1....68..85...1..9....4..";
    let mut sd = Sudoku::parse(hard).unwrap();
    assert!(sd.solve() && sd.is_solved());
    assert_eq!(sd.b[0], [8, 1, 2, 7, 5, 3, 6, 4, 9]); // the unique solution's first row
    assert!(Sudoku::parse(&format!("55{}", ".".repeat(79))).is_none()); // two 5s in row 0
    // row 0 holds 1..8 so cell (0,8) needs a 9, but a 9 already sits below it in column 8: no solution
    let bad = format!("12345678.{}9{}", ".".repeat(8), ".".repeat(63));
    assert!(!Sudoku::parse(&bad).unwrap().solve());
    // random puzzles: a valid solved grid, digits relabelled, 45 cells blanked; the solver must return SOME valid completion
    let mut rng = Rng::new(28);
    for _ in 0..300 {
        let mut perm: Vec<u8> = (1..=9).collect();
        rng.shuffle(&mut perm);
        let mut cells: Vec<u8> = (0..81)
            .map(|i| perm[((i / 9) * 3 + (i / 9) / 3 + i % 9) % 9])
            .collect();
        let solved = cells.clone();
        for _ in 0..45 {
            let i = rng.below(81);
            cells[i] = 0;
        }
        let text: String = cells
            .iter()
            .map(|&d| if d == 0 { '.' } else { (b'0' + d) as char })
            .collect();
        let mut sd = Sudoku::parse(&text).unwrap();
        assert!(sd.solve() && sd.is_solved(), "{text}");
        for (i, &d) in cells.iter().enumerate() {
            assert!(
                d == 0 || sd.b[i / 9][i % 9] == d,
                "givens must be preserved"
            );
        }
        assert!(solved.len() == 81);
    }
}

// ================================================================================================
/// Q29. PARTITION TO K EQUAL SUM SUBSETS. Can `nums` be split into k non-empty subsets with equal sums?
///   [4,3,2,3,5,2,1], k = 4 -> true;   [1,2,3,4], k = 3 -> false
///
/// APPROACH. Necessary: `sum % k == 0` and `max <= sum / k`. Backtracking assigns each number (sorted DESCENDING so big items
/// fail early) to one of k buckets whose running sum must not exceed the target. Key prunings: skip a bucket whose current sum equals an
/// earlier bucket's (identical states, symmetric), and stop after the first EMPTY bucket is tried. Worst case O(k^n)
/// but fast in practice. Optimal alternative: BITMASK DP over subsets, `dp[mask]` = sum of chosen items modulo target
/// (or -1 if unreachable), O(2^n * n), the oracle here.
/// RUST. Sort with `sort_unstable_by(|a, b| b.cmp(a))`. The "equal to an earlier bucket" test is
/// `buckets[..b].contains(&buckets[b])`. `usize` sums never go negative because we add before the recursive call and
/// subtract after (symmetric unchoose).
/// INTERVIEWER IS TESTING: the symmetry pruning, and recognising the bitmask-DP alternative for n <= 16.
fn can_partition_k(nums: &[usize], k: usize) -> bool {
    fn go(i: usize, nums: &[usize], buckets: &mut Vec<usize>, target: usize) -> bool {
        if i == nums.len() {
            return true;
        }
        for b in 0..buckets.len() {
            if buckets[..b].contains(&buckets[b]) || buckets[b] + nums[i] > target {
                continue;
            }
            buckets[b] += nums[i]; // choose
            if go(i + 1, nums, buckets, target) {
                return true; // explore
            }
            buckets[b] -= nums[i]; // unchoose
        }
        false
    }
    let total: usize = nums.iter().sum();
    if k == 0 || nums.len() < k || !total.is_multiple_of(k) {
        return false;
    }
    let target = total / k;
    let mut v = nums.to_vec();
    v.sort_unstable_by(|a, b| b.cmp(a));
    if v[0] > target {
        return false;
    }
    go(0, &v, &mut vec![0; k], target)
}
fn can_partition_k_mask(nums: &[usize], k: usize) -> bool {
    let total: usize = nums.iter().sum();
    if k == 0 || nums.len() < k || !total.is_multiple_of(k) {
        return false;
    }
    let target = total / k;
    let n = nums.len();
    let mut dp: Vec<Option<usize>> = vec![None; 1 << n]; // sum of the mask modulo target, None = unreachable
    dp[0] = Some(0);
    for mask in 0..1usize << n {
        let Some(cur) = dp[mask] else { continue };
        for i in 0..n {
            if mask >> i & 1 == 0 && cur + nums[i] <= target {
                dp[mask | 1 << i] = Some((cur + nums[i]) % target);
            }
        }
    }
    dp[(1 << n) - 1] == Some(0)
}
fn q29() {
    let mut rng = Rng::new(29);
    for _ in 0..CASES {
        let n = 1 + rng.below(10);
        let v: Vec<usize> = (0..n).map(|_| 1 + rng.below(6)).collect();
        let k = 1 + rng.below(4);
        assert_eq!(
            can_partition_k(&v, k),
            can_partition_k_mask(&v, k),
            "{v:?} k={k}"
        );
    }
    assert!(can_partition_k(&[4, 3, 2, 3, 5, 2, 1], 4));
    assert!(!can_partition_k(&[1, 2, 3, 4], 3));
    assert!(!can_partition_k(&[2, 2, 2, 2, 3, 4, 5], 4)); // the 4 would need a 1
    assert!(can_partition_k(&[1, 1, 1, 1], 4));
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q26", q26), ("Q28", q28), ("Q29", q29)];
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
    fn q26_checks() {
        q26();
    }
    #[test]
    fn q28_checks() {
        q28();
    }
    #[test]
    fn q29_checks() {
        q29();
    }

    // behaviour the header promises
    #[test]
    fn constraint_search_on_the_classic_inputs() {
        assert_eq!(count_queens(8), 92);
        assert_eq!(solve_queens(4).len(), 2);
        assert!(can_partition_k(&[4, 3, 2, 3, 5, 2, 1], 4));
        assert!(!can_partition_k_mask(&[1, 2, 3, 4], 3));
    }
}
