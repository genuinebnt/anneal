//! RECIPE 4710 (interview): hard DP: regex and wildcard matching, interleaving strings, distinct subsequences, Burst Balloons, egg dropping.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; the hard DP questions, where the state or the loop order is the whole trick.   Run: cargo run --release --example dp_matching_interval_questions
//! COMMON USES: on-sites, glob and pattern matchers, merge checks, interval and game DP.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q16. Regular Expression Matching and Wildcard Matching (2-D DP). [Hard] [asked: common]
//! Q17. Interleaving String and Distinct Subsequences. [Hard] [asked: occasional]
//! Q18. Burst Balloons (interval DP). [Hard] [asked: common]
//! Q19. Egg Dropping (O(k n^2) table and the O(k log n) idea). [Hard] [asked: common]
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

// ================================================================================================
/// Q16. REGULAR EXPRESSION MATCHING (`.` any one char, `x*` zero or more x) and WILDCARD MATCHING (`?` any one char,
/// `*` any sequence). Whole-string match.
///   regex: "aa" vs "a*" -> true; "ab" vs ".*" -> true; "mississippi" vs "mis*is*p*." -> false
///   wildcard: "adceb" vs "*a*b" -> true; "acdcb" vs "a*c?b" -> false
///
/// APPROACH. Brute force: recursion on the first characters, exponential for stars. DP state `dp[i][j]` = `s[..i]` matches
/// `p[..j]`. Regex: if `p[j-1] == '*'` then `dp[i][j] = dp[i][j-2]` (zero copies) `|| (s[i-1] matches p[j-2] && dp[i-1][j])`
/// (one more copy); else `s[i-1] matches p[j-1] && dp[i-1][j-1]`. Base row: patterns like `a*b*` match the empty string.
/// Wildcard: `*` matches empty (`dp[i][j-1]`) or one more char (`dp[i-1][j]`). O(nm) time. Wildcard also has an O(1)-space
/// GREEDY: remember the last `*` and where it started matching, backtrack to it on mismatch; worst case O(nm), usually linear.
/// RUST. Patterns as `&[u8]`; `j >= 2` is guaranteed in valid regexes (a `*` always follows a char) but check it, because
/// `j - 2` on `usize` panics. The oracles are the textbook recursive matchers, independent of the tables.
/// INTERVIEWER IS TESTING: the empty-prefix base row, and why `.*` / leading `*` behave differently in the two problems.
fn regex_match(s: &[u8], p: &[u8]) -> bool {
    let (n, m) = (s.len(), p.len());
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;
    for j in 2..=m {
        dp[0][j] = p[j - 1] == b'*' && dp[0][j - 2];
    }
    for i in 1..=n {
        for j in 1..=m {
            dp[i][j] = if p[j - 1] == b'*' {
                j >= 2
                    && (dp[i][j - 2]
                        || ((p[j - 2] == b'.' || p[j - 2] == s[i - 1]) && dp[i - 1][j]))
            } else {
                (p[j - 1] == b'.' || p[j - 1] == s[i - 1]) && dp[i - 1][j - 1]
            };
        }
    }
    dp[n][m]
}
fn regex_rec(s: &[u8], p: &[u8]) -> bool {
    if p.is_empty() {
        return s.is_empty();
    }
    let first = !s.is_empty() && (p[0] == s[0] || p[0] == b'.');
    if p.len() >= 2 && p[1] == b'*' {
        regex_rec(s, &p[2..]) || (first && regex_rec(&s[1..], p))
    } else {
        first && regex_rec(&s[1..], &p[1..])
    }
}
fn wildcard_dp(s: &[u8], p: &[u8]) -> bool {
    let (n, m) = (s.len(), p.len());
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;
    for j in 1..=m {
        dp[0][j] = p[j - 1] == b'*' && dp[0][j - 1];
    }
    for i in 1..=n {
        for j in 1..=m {
            dp[i][j] = if p[j - 1] == b'*' {
                dp[i][j - 1] || dp[i - 1][j]
            } else {
                (p[j - 1] == b'?' || p[j - 1] == s[i - 1]) && dp[i - 1][j - 1]
            };
        }
    }
    dp[n][m]
}
fn wildcard_greedy(s: &[u8], p: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None; // (pattern index after '*', text index it currently absorbs up to)
    while i < s.len() {
        if j < p.len() && (p[j] == b'?' || p[j] == s[i]) {
            i += 1;
            j += 1;
        } else if j < p.len() && p[j] == b'*' {
            star = Some((j + 1, i));
            j += 1;
        } else if let Some((sj, si)) = star {
            star = Some((sj, si + 1));
            (j, i) = (sj, si + 1);
        } else {
            return false;
        }
    }
    p[j..].iter().all(|&c| c == b'*')
}
fn wildcard_rec(s: &[u8], p: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => wildcard_rec(s, &p[1..]) || (!s.is_empty() && wildcard_rec(&s[1..], p)),
        Some(&c) => !s.is_empty() && (c == b'?' || c == s[0]) && wildcard_rec(&s[1..], &p[1..]),
    }
}
fn q16() {
    let mut rng = Rng::new(16);
    for _ in 0..CASES {
        let s = rng.string("ab", 7);
        let mut re = String::new();
        for _ in 0..rng.below(5) {
            re.push(['a', 'b', '.'][rng.below(3)]);
            if rng.below(2) == 0 {
                re.push('*');
            }
        }
        assert_eq!(
            regex_match(s.as_bytes(), re.as_bytes()),
            regex_rec(s.as_bytes(), re.as_bytes()),
            "{s:?} {re:?}"
        );
        let w = rng.string("ab?*", 6);
        let want = wildcard_rec(s.as_bytes(), w.as_bytes());
        assert_eq!(wildcard_dp(s.as_bytes(), w.as_bytes()), want, "{s:?} {w:?}");
        assert_eq!(
            wildcard_greedy(s.as_bytes(), w.as_bytes()),
            want,
            "{s:?} {w:?}"
        );
    }
    assert!(regex_match(b"aa", b"a*"));
    assert!(regex_match(b"ab", b".*"));
    assert!(!regex_match(b"mississippi", b"mis*is*p*."));
    assert!(regex_match(b"", b"a*b*"));
    assert!(wildcard_dp(b"adceb", b"*a*b") && wildcard_greedy(b"adceb", b"*a*b"));
    assert!(!wildcard_dp(b"acdcb", b"a*c?b") && !wildcard_greedy(b"acdcb", b"a*c?b"));
}

// ================================================================================================
/// Q17. INTERLEAVING STRING (is `s3` an interleaving of `s1` and `s2`, each kept in order?) and DISTINCT SUBSEQUENCES
/// (how many subsequences of `s` equal `t`?).
///   interleave "aabcc","dbbca","aadbbcbcac" -> true;   distinct "rabbbit","rabbit" -> 3
///
/// APPROACH. Interleaving: length check first, then `dp[i][j]` = `s3[..i+j]` is an interleaving of `s1[..i]`, `s2[..j]`:
/// `(dp[i-1][j] && s1[i-1] == s3[i+j-1]) || (dp[i][j-1] && s2[j-1] == s3[i+j-1])`; one rolling row, O(nm) time, O(m) space.
/// Distinct subsequences: `dp[j]` = ways to form `t[..j]` from the processed prefix of `s`; for each char of s, scan j DOWNWARDS
/// and add `dp[j-1]` when `s[i] == t[j-1]` (descending so each char of s is used at most once per target position).
/// Brute force for both: recursion on the first characters. Pattern: 2-D sequence DP like LCS.
/// RUST. `u64` for counts; base `dp[0] = 1` (empty target). The descending loop is the same trick as 0/1 knapsack.
/// INTERVIEWER IS TESTING: the length precheck, rolling-row direction, and spotting the knapsack similarity.
fn is_interleave(a: &[u8], b: &[u8], c: &[u8]) -> bool {
    if a.len() + b.len() != c.len() {
        return false;
    }
    let mut dp = vec![false; b.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            dp[j] = if i == 0 && j == 0 {
                true
            } else {
                (i > 0 && dp[j] && a[i - 1] == c[i + j - 1])
                    || (j > 0 && dp[j - 1] && b[j - 1] == c[i + j - 1])
            };
        }
    }
    dp[b.len()]
}
fn interleave_rec(a: &[u8], b: &[u8], c: &[u8]) -> bool {
    match c.first() {
        None => a.is_empty() && b.is_empty(),
        Some(&x) => {
            (a.first() == Some(&x) && interleave_rec(&a[1..], b, &c[1..]))
                || (b.first() == Some(&x) && interleave_rec(a, &b[1..], &c[1..]))
        }
    }
}
fn num_distinct(s: &[u8], t: &[u8]) -> u64 {
    let mut dp = vec![0u64; t.len() + 1];
    dp[0] = 1;
    for &c in s {
        for j in (1..=t.len()).rev() {
            if t[j - 1] == c {
                dp[j] += dp[j - 1];
            }
        }
    }
    dp[t.len()]
}
fn distinct_rec(s: &[u8], t: &[u8]) -> u64 {
    if t.is_empty() {
        return 1;
    }
    if s.len() < t.len() {
        return 0;
    }
    distinct_rec(&s[1..], t)
        + if s[0] == t[0] {
            distinct_rec(&s[1..], &t[1..])
        } else {
            0
        }
}
fn q17() {
    let mut rng = Rng::new(17);
    for _ in 0..CASES {
        let (a, b) = (rng.string("ab", 5), rng.string("ab", 5));
        let mut c: Vec<u8> = a.bytes().chain(b.bytes()).collect();
        if rng.below(2) == 0 {
            rng.shuffle(&mut c); // sometimes a true interleaving by luck, mostly not
        }
        assert_eq!(
            is_interleave(a.as_bytes(), b.as_bytes(), &c),
            interleave_rec(a.as_bytes(), b.as_bytes(), &c),
            "{a:?} {b:?} {c:?}"
        );
        let (s, t) = (rng.string("ab", 10), rng.string("ab", 4));
        assert_eq!(
            num_distinct(s.as_bytes(), t.as_bytes()),
            distinct_rec(s.as_bytes(), t.as_bytes()),
            "{s:?} {t:?}"
        );
    }
    assert!(is_interleave(b"aabcc", b"dbbca", b"aadbbcbcac"));
    assert!(!is_interleave(b"aabcc", b"dbbca", b"aadbbbaccc"));
    assert_eq!(num_distinct(b"rabbbit", b"rabbit"), 3);
    assert_eq!(num_distinct(b"babgbag", b"bag"), 5);
}

// ================================================================================================
/// Q18. BURST BALLOONS. Bursting balloon i earns `nums[i-1] * nums[i] * nums[i+1]` (out-of-range counts as 1). Maximise the
/// total coins over the best order.   [3,1,5,8] -> 167
///
/// APPROACH. Brute force: try every burst order, O(n!). The trick: think of the LAST balloon to burst in an interval. INTERVAL
/// DP over the open interval `(l, r)` of a padded array `[1, nums.., 1]`: `dp[l][r] = max over k in (l, r) of
/// dp[l][k] + dp[k][r] + a[l]*a[k]*a[r]` (k is last, so its neighbours are exactly l and r, and the two sides are
/// independent). Iterate by increasing interval length. O(n^3) time, O(n^2) space.
/// RUST. Pad with `1` on both ends (`Vec::with_capacity` + push). Loop `len` from 2 up to `n + 1`, compute `r = l + len`;
/// all indices stay in range and no subtraction can underflow.
/// INTERVIEWER IS TESTING: do you flip the question ("last to burst") so that subproblems stop interacting.
fn burst_balloons(nums: &[i64]) -> i64 {
    let mut a = vec![1];
    a.extend_from_slice(nums);
    a.push(1);
    let n = a.len();
    let mut dp = vec![vec![0i64; n]; n];
    for len in 2..n {
        for l in 0..n - len {
            let r = l + len;
            for k in l + 1..r {
                dp[l][r] = dp[l][r].max(dp[l][k] + dp[k][r] + a[l] * a[k] * a[r]);
            }
        }
    }
    dp[0][n - 1]
}
fn burst_brute(v: &mut Vec<i64>) -> i64 {
    if v.is_empty() {
        return 0;
    }
    let mut best = 0;
    for i in 0..v.len() {
        let left = if i > 0 { v[i - 1] } else { 1 };
        let right = if i + 1 < v.len() { v[i + 1] } else { 1 };
        let gain = left * v[i] * right;
        let x = v.remove(i);
        best = best.max(gain + burst_brute(v));
        v.insert(i, x);
    }
    best
}
fn q18() {
    let mut rng = Rng::new(18);
    for _ in 0..CASES {
        let n = rng.below(7);
        let v = rng.vec(n, 0, 9);
        assert_eq!(burst_balloons(&v), burst_brute(&mut v.clone()), "{v:?}");
    }
    assert_eq!(burst_balloons(&[3, 1, 5, 8]), 167);
    assert_eq!(burst_balloons(&[]), 0);
}

// ================================================================================================
/// Q19. EGG DROPPING. With `k` eggs and a building of `n` floors, what is the minimum number of drops needed in the WORST
/// case to find the critical floor?   k = 2, n = 100 -> 14;   k = 1, n = 5 -> 5;   k = 3, n = 14 -> 4
///
/// APPROACH. Classic DP `dp[e][f]` = worst-case drops with e eggs and f floors: try dropping from floor x:
/// `1 + max(dp[e-1][x-1] (breaks), dp[e][f-x] (survives))`, take the min over x. O(k n^2). Because `dp[e-1][x-1]` rises and
/// `dp[e][f-x]` falls with x, the best x is at their crossing: BINARY SEARCH x for O(k n log n). Better, FLIP THE DP: let
/// `f[m][e]` = the maximum number of floors you can fully resolve with m drops and e eggs; then
/// `f[m][e] = f[m-1][e-1] + f[m-1][e] + 1` (drop, then either below or above). Find the smallest m with `f[m][k] >= n`.
/// With rolling `f[e]` each drop costs O(k) and m is O(log n) when k is large (at most n, and about n^(1/k) for small k),
/// so roughly O(k log n). Brute force oracle: the O(k n^2) table (and a pure recursion for tiny inputs).
/// RUST. Update the 1-D array with `e` descending so `f[e-1]` is still the previous move's value; sizes are small `usize`.
/// INTERVIEWER IS TESTING: do you spot the monotone structure, and can you explain the "floors per drops" inversion.
fn egg_moves(k: usize, n: usize) -> usize {
    let mut f = vec![0usize; k + 1]; // f[e] = floors resolvable with e eggs and the current number of drops
    let mut m = 0;
    while f[k] < n {
        m += 1;
        for e in (1..=k).rev() {
            f[e] = f[e] + f[e - 1] + 1;
        }
    }
    m
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn egg_table(k: usize, n: usize) -> usize {
    let mut dp = vec![vec![0usize; n + 1]; k + 1];
    for f in 1..=n {
        dp[1][f] = f;
    }
    for e in 2..=k {
        for f in 1..=n {
            dp[e][f] = (1..=f)
                .map(|x| 1 + dp[e - 1][x - 1].max(dp[e][f - x]))
                .min()
                .unwrap();
        }
    }
    dp[k][n]
}
fn egg_rec(k: usize, n: usize) -> usize {
    if n == 0 || n == 1 {
        return n;
    }
    if k == 1 {
        return n;
    }
    (1..=n)
        .map(|x| 1 + egg_rec(k - 1, x - 1).max(egg_rec(k, n - x)))
        .min()
        .unwrap()
}
fn q19() {
    for k in 1..=3 {
        for n in 0..=9 {
            assert_eq!(egg_rec(k, n), egg_table(k, n), "k={k} n={n}");
        }
    }
    let mut rng = Rng::new(19);
    for _ in 0..CASES {
        let (k, n) = (1 + rng.below(5), rng.below(60));
        assert_eq!(egg_moves(k, n), egg_table(k, n), "k={k} n={n}");
    }
    assert_eq!(egg_moves(2, 100), 14);
    assert_eq!(egg_moves(1, 5), 5);
    assert_eq!(egg_moves(3, 14), 4);
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q16", q16), ("Q17", q17), ("Q18", q18), ("Q19", q19)];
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
    fn q16_checks() {
        q16();
    }
    #[test]
    fn q17_checks() {
        q17();
    }
    #[test]
    fn q18_checks() {
        q18();
    }
    #[test]
    fn q19_checks() {
        q19();
    }

    // behaviour the header promises
    #[test]
    fn matchers_on_the_classic_inputs() {
        assert!(regex_match(b"aa", b"a*") && regex_match(b"ab", b".*"));
        assert!(!regex_match(b"mississippi", b"mis*is*p*."));
        assert!(wildcard_dp(b"adceb", b"*a*b") && !wildcard_greedy(b"acdcb", b"a*c?b"));
    }
    #[test]
    fn hard_dp_on_the_classic_inputs() {
        assert_eq!(num_distinct(b"rabbbit", b"rabbit"), 3);
        assert_eq!(burst_balloons(&[3, 1, 5, 8]), 167);
        assert_eq!(egg_moves(2, 100), 14);
    }
}
