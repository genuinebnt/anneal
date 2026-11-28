//! RECIPE 4707 (interview): DP over two strings: Longest Common Subsequence, Edit Distance, Longest Palindromic Subsequence.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; filling a 2-D table over two prefixes and reading an answer back out of it.   Run: cargo run --release --example dp_two_string_questions
//! COMMON USES: phone screens and on-sites, diff tools, spell checkers, fuzzy matching, DNA alignment.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q5. Longest Common Subsequence (2-D table, rolling rows, memoisation, reconstruction). [Medium] [asked: very common]
//! Q6. Edit Distance (Levenshtein). [Medium] [asked: very common]
//! Q12. Longest Palindromic Subsequence. [Medium] [asked: common]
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
//! Questions 5 and 6 each implement tabulation, memoisation with a `HashMap`, memoisation with a
//! `Vec<Option<_>>` and a space-optimised rolling array, and assert they all agree.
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
/// Q5. LONGEST COMMON SUBSEQUENCE of two strings (and reconstruct one).   "abcde","ace" -> 3 ("ace")
///
/// APPROACH. Brute force: every subsequence of `a` tested against `b`, O(2^n * m). DP state `dp[i][j]` = LCS of
/// `a[..i]` and `b[..j]`: if the last chars match `dp[i-1][j-1] + 1` else `max(dp[i-1][j], dp[i][j-1])`. O(nm) time.
/// Row i depends only on row i-1, so keep TWO rows (or one row plus a saved diagonal): O(min(n,m)) space. To recover the
/// string, keep the full table and walk back from `(n, m)`. Variants built from the same table: shortest common
/// supersequence, edit distance with only insert/delete, diff tools. Four implementations below must agree.
/// RUST. Work on `&[u8]` for ASCII; for Unicode collect `Vec<char>`. Index the table as `dp[i][j]` with a leading row/column
/// of zeros so no `i - 1` underflow happens at 0.
/// INTERVIEWER IS TESTING: base-case row/column, the walk-back, and the rolling-row follow-up.
fn lcs_tab(a: &[u8], b: &[u8]) -> Vec<Vec<usize>> {
    let mut dp = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            dp[i][j] = if a[i - 1] == b[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }
    dp
}
fn lcs_rolling(a: &[u8], b: &[u8]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        let mut cur = vec![0usize; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = if a[i - 1] == b[j - 1] {
                prev[j - 1] + 1
            } else {
                prev[j].max(cur[j - 1])
            };
        }
        prev = cur;
    }
    prev[b.len()]
}
fn lcs_memo_vec(
    a: &[u8],
    b: &[u8],
    i: usize,
    j: usize,
    memo: &mut Vec<Vec<Option<usize>>>,
) -> usize {
    if i == 0 || j == 0 {
        return 0;
    }
    if let Some(v) = memo[i][j] {
        return v;
    }
    let v = if a[i - 1] == b[j - 1] {
        lcs_memo_vec(a, b, i - 1, j - 1, memo) + 1
    } else {
        lcs_memo_vec(a, b, i - 1, j, memo).max(lcs_memo_vec(a, b, i, j - 1, memo))
    };
    memo[i][j] = Some(v);
    v
}
fn lcs_memo_hash(
    a: &[u8],
    b: &[u8],
    i: usize,
    j: usize,
    memo: &mut HashMap<(usize, usize), usize>,
) -> usize {
    if i == 0 || j == 0 {
        return 0;
    }
    if let Some(&v) = memo.get(&(i, j)) {
        return v;
    }
    let v = if a[i - 1] == b[j - 1] {
        lcs_memo_hash(a, b, i - 1, j - 1, memo) + 1
    } else {
        lcs_memo_hash(a, b, i - 1, j, memo).max(lcs_memo_hash(a, b, i, j - 1, memo))
    };
    memo.insert((i, j), v);
    v
}
fn lcs_string(a: &[u8], b: &[u8]) -> Vec<u8> {
    let dp = lcs_tab(a, b);
    let (mut i, mut j, mut out) = (a.len(), b.len(), vec![]);
    while i > 0 && j > 0 {
        if a[i - 1] == b[j - 1] {
            out.push(a[i - 1]);
            i -= 1;
            j -= 1;
        } else if dp[i - 1][j] >= dp[i][j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out.reverse();
    out
}
fn is_subsequence(x: &[u8], y: &[u8]) -> bool {
    let mut it = y.iter();
    x.iter().all(|c| it.any(|d| d == c))
}
fn q5() {
    let mut rng = Rng::new(5);
    for _ in 0..CASES {
        let (a, b) = (rng.string("abc", 8), rng.string("abc", 8));
        let (a, b) = (a.as_bytes(), b.as_bytes());
        let mut want = 0;
        for mask in 0u32..1 << a.len() {
            let sub: Vec<u8> = (0..a.len())
                .filter(|&i| mask >> i & 1 == 1)
                .map(|i| a[i])
                .collect();
            if sub.len() > want && is_subsequence(&sub, b) {
                want = sub.len();
            }
        }
        let table = lcs_tab(a, b);
        assert_eq!(table[a.len()][b.len()], want);
        assert_eq!(lcs_rolling(a, b), want);
        assert_eq!(
            lcs_memo_vec(
                a,
                b,
                a.len(),
                b.len(),
                &mut vec![vec![None; b.len() + 1]; a.len() + 1]
            ),
            want
        );
        assert_eq!(
            lcs_memo_hash(a, b, a.len(), b.len(), &mut HashMap::new()),
            want
        );
        let s = lcs_string(a, b);
        assert!(s.len() == want && is_subsequence(&s, a) && is_subsequence(&s, b));
    }
    assert_eq!(lcs_rolling(b"abcde", b"ace"), 3);
    assert_eq!(lcs_string(b"abcde", b"ace"), b"ace");
}

// ================================================================================================
/// Q6. EDIT DISTANCE (Levenshtein): fewest insert / delete / replace operations to turn `word1` into `word2`.
///   "horse" -> "ros" = 3;   "intention" -> "execution" = 5
///
/// APPROACH. Brute force: try all three operations at the first mismatch, O(3^n). DP state `dp[i][j]` = distance between
/// the first i chars of a and the first j chars of b: equal chars -> `dp[i-1][j-1]`, else `1 + min(dp[i-1][j] (delete),
/// dp[i][j-1] (insert), dp[i-1][j-1] (replace))`. Base: `dp[i][0] = i`, `dp[0][j] = j`. O(nm) time; two rolling rows
/// (or one) give O(min(n,m)) space. Tabulation, rolling and `HashMap` memo asserted equal. Related: LCS (Q5),
/// one-edit-distance, Damerau (adds transposition), banded edit distance for near-equal strings in O(k n).
/// RUST. Collect `Vec<char>` first for Unicode; edit distance by bytes would count a multi-byte char as several edits.
/// INTERVIEWER IS TESTING: base rows, which of the three predecessors is which operation, space reduction.
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn edit_tab(a: &[char], b: &[char]) -> usize {
    let mut dp = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        dp[i][0] = i;
    }
    for j in 0..=b.len() {
        dp[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            dp[i][j] = if a[i - 1] == b[j - 1] {
                dp[i - 1][j - 1]
            } else {
                1 + dp[i - 1][j].min(dp[i][j - 1]).min(dp[i - 1][j - 1])
            };
        }
    }
    dp[a.len()][b.len()]
}
fn edit_rolling(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diag = row[0]; // dp[i-1][j-1]
        row[0] = i;
        for j in 1..=b.len() {
            let up = row[j]; // dp[i-1][j]
            row[j] = if a[i - 1] == b[j - 1] {
                diag
            } else {
                1 + up.min(row[j - 1]).min(diag)
            };
            diag = up;
        }
    }
    row[b.len()]
}
fn edit_memo(
    a: &[char],
    b: &[char],
    i: usize,
    j: usize,
    memo: &mut HashMap<(usize, usize), usize>,
) -> usize {
    if i == 0 {
        return j;
    }
    if j == 0 {
        return i;
    }
    if let Some(&v) = memo.get(&(i, j)) {
        return v;
    }
    let v = if a[i - 1] == b[j - 1] {
        edit_memo(a, b, i - 1, j - 1, memo)
    } else {
        1 + edit_memo(a, b, i - 1, j, memo)
            .min(edit_memo(a, b, i, j - 1, memo))
            .min(edit_memo(a, b, i - 1, j - 1, memo))
    };
    memo.insert((i, j), v);
    v
}
fn edit_brute(a: &[char], b: &[char]) -> usize {
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len());
    }
    if a[0] == b[0] {
        return edit_brute(&a[1..], &b[1..]);
    }
    1 + edit_brute(&a[1..], b)
        .min(edit_brute(a, &b[1..]))
        .min(edit_brute(&a[1..], &b[1..]))
}
fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}
fn q6() {
    let mut rng = Rng::new(6);
    for _ in 0..CASES {
        let (a, b) = (chars(&rng.string("abc", 6)), chars(&rng.string("abc", 6)));
        let want = edit_brute(&a, &b);
        assert_eq!(edit_tab(&a, &b), want, "{a:?} {b:?}");
        assert_eq!(edit_rolling(&a, &b), want);
        assert_eq!(
            edit_memo(&a, &b, a.len(), b.len(), &mut HashMap::new()),
            want
        );
    }
    assert_eq!(edit_tab(&chars("horse"), &chars("ros")), 3);
    assert_eq!(edit_rolling(&chars("intention"), &chars("execution")), 5);
    assert_eq!(edit_tab(&chars("héllo"), &chars("hello")), 1); // one edit by chars, would be 2 by bytes
}

// ================================================================================================
/// Q12. LONGEST PALINDROMIC SUBSEQUENCE (not contiguous).   "bbbab" -> 4 ("bbbb");   "cbbd" -> 2
///
/// APPROACH. Brute force: all subsequences, O(2^n). INTERVAL DP: `dp[i][j]` = answer for `s[i..=j]`: if the ends match
/// `dp[i+1][j-1] + 2` else `max(dp[i+1][j], dp[i][j-1])`; base `dp[i][i] = 1`. Fill with i descending, j ascending (the
/// cells it needs are below / to the left). O(n^2) time and O(n) space with a rolling row. Equivalent: LCS of `s` and
/// reverse(s). Minimum insertions to make a string a palindrome = n - this answer.
/// RUST. Iterate `i` from `n - 1` down to 0 with `(0..n).rev()`; never write `for i in n-1..=0`. Cells where `j < i` are
/// treated as 0, which a zero-initialised table gives for free.
/// INTERVIEWER IS TESTING: iteration order of an interval DP, and the LCS-with-reverse equivalence.
fn lps(s: &[u8]) -> usize {
    let n = s.len();
    let mut dp = vec![vec![0usize; n]; n];
    for i in (0..n).rev() {
        dp[i][i] = 1;
        for j in i + 1..n {
            dp[i][j] = if s[i] == s[j] {
                dp[i + 1][j - 1] + 2
            } else {
                dp[i + 1][j].max(dp[i][j - 1])
            };
        }
    }
    if n == 0 { 0 } else { dp[0][n - 1] }
}
fn q12() {
    let mut rng = Rng::new(12);
    for _ in 0..CASES {
        let s = rng.string("abc", 10);
        let b = s.as_bytes();
        let mut want = 0;
        for mask in 0u32..1 << b.len() {
            let sub: Vec<u8> = (0..b.len())
                .filter(|&i| mask >> i & 1 == 1)
                .map(|i| b[i])
                .collect();
            if sub.iter().eq(sub.iter().rev()) {
                want = want.max(sub.len());
            }
        }
        assert_eq!(lps(b), want, "{s:?}");
        let rev: Vec<u8> = b.iter().rev().copied().collect();
        assert_eq!(lcs_rolling(b, &rev), want);
    }
    assert_eq!(lps(b"bbbab"), 4);
    assert_eq!(lps(b"cbbd"), 2);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q5", q5), ("Q6", q6), ("Q12", q12)];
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
    fn q5_checks() {
        q5();
    }
    #[test]
    fn q6_checks() {
        q6();
    }
    #[test]
    fn q12_checks() {
        q12();
    }

    // behaviour the header promises
    #[test]
    fn two_string_tables_on_the_classic_inputs() {
        assert_eq!(lcs_rolling(b"abcde", b"ace"), 3);
        assert_eq!(edit_rolling(&chars("horse"), &chars("ros")), 3);
        assert_eq!(edit_rolling(&chars(""), &chars("abc")), 3);
        assert_eq!(lps(b"bbbab"), 4);
    }
}
