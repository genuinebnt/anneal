//! RECIPE 4712 (interview): backtracking over strings and grids: Generate Parentheses, phone letters, palindrome partitioning, IP addresses, Word Search.
//! LEVEL: advanced
//! Use in: preparing for coding interviews; cutting a string into valid pieces, and marking grid cells in place while you search.   Run: cargo run --release --example backtracking_strings_grid_questions
//! COMMON USES: phone screens and on-sites, tokenisers, input generators, word games.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the dynamic programming and backtracking set below shares one numbering)
//! Q24. Generate Parentheses and Letter Combinations of a Phone Number. [Medium] [asked: very common]
//! Q25. Palindrome Partitioning and Restore IP Addresses. [Medium] [asked: common]
//! Q27. Word Search (grid backtracking with in-place marking). [Medium] [asked: very common]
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

use std::collections::{BTreeSet, HashSet};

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
/// Q24. GENERATE PARENTHESES (all well-formed strings of n pairs) and LETTER COMBINATIONS OF A PHONE NUMBER.
///   n = 3 -> ["((()))","(()())","(())()","()(())","()()()"];   "23" -> ["ad","ae","af","bd","be","bf","cd","ce","cf"]
///
/// APPROACH. Parentheses: brute force generates all 2^(2n) strings and filters. Backtracking with two counters: add '('
/// while `open < n`, add ')' while `close < open`; every path is valid, so no filtering. Output size is the Catalan number
/// C(n) ~ 4^n / n^1.5. Phone: depth-first over digits, appending each mapped letter (or an iterative queue / odometer
/// product), 3^a * 4^b results. Empty input -> empty output (not `[""]`).
/// RUST. Build into one reusable `String` / `Vec<u8>` with `push` and `pop`, cloning only at a leaf. A `const` array of
/// `&str` indexed by `digit - b'2'` is the map.
/// INTERVIEWER IS TESTING: the pruning rule (`close < open`), and the empty-input edge case.
fn generate_parentheses(n: usize) -> Vec<String> {
    fn go(open: usize, close: usize, n: usize, cur: &mut String, out: &mut Vec<String>) {
        if cur.len() == 2 * n {
            out.push(cur.clone());
            return;
        }
        if open < n {
            cur.push('(');
            go(open + 1, close, n, cur, out);
            cur.pop();
        }
        if close < open {
            cur.push(')');
            go(open, close + 1, n, cur, out);
            cur.pop();
        }
    }
    let mut out = vec![];
    go(0, 0, n, &mut String::new(), &mut out);
    out
}
const KEYS: [&str; 8] = ["abc", "def", "ghi", "jkl", "mno", "pqrs", "tuv", "wxyz"];
fn letter_combinations(digits: &str) -> Vec<String> {
    fn go(i: usize, d: &[u8], cur: &mut String, out: &mut Vec<String>) {
        if i == d.len() {
            out.push(cur.clone());
            return;
        }
        for ch in KEYS[(d[i] - b'2') as usize].chars() {
            cur.push(ch);
            go(i + 1, d, cur, out);
            cur.pop();
        }
    }
    if digits.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    go(0, digits.as_bytes(), &mut String::new(), &mut out);
    out
}
fn q24() {
    for n in 0..=6 {
        let want: Vec<String> = (0u32..1 << (2 * n))
            .rev()
            .map(|m| {
                (0..2 * n)
                    .rev()
                    .map(|i| if m >> i & 1 == 1 { '(' } else { ')' })
                    .collect::<String>()
            })
            .filter(|s| {
                let mut bal = 0i32;
                s.chars().all(|c| {
                    bal += if c == '(' { 1 } else { -1 };
                    bal >= 0
                }) && bal == 0
            })
            .collect();
        assert_eq!(generate_parentheses(n), want, "n={n}");
    }
    let mut rng = Rng::new(24);
    for _ in 0..CASES {
        let d = rng.string("23456789", 4);
        let got = letter_combinations(&d);
        let total: usize = d.bytes().map(|b| KEYS[(b - b'2') as usize].len()).product();
        assert_eq!(got.len(), if d.is_empty() { 0 } else { total });
        // odometer oracle: decode the k-th combination from a mixed-radix number
        for (k, s) in got.iter().enumerate() {
            let mut rest = k;
            let mut want: Vec<char> = vec![];
            for b in d.bytes().rev() {
                let letters: Vec<char> = KEYS[(b - b'2') as usize].chars().collect();
                want.push(letters[rest % letters.len()]);
                rest /= letters.len();
            }
            want.reverse();
            assert_eq!(*s, want.into_iter().collect::<String>());
        }
    }
    assert_eq!(
        generate_parentheses(3),
        vec!["((()))", "(()())", "(())()", "()(())", "()()()"]
    );
    assert_eq!(letter_combinations("23").len(), 9);
}

// ================================================================================================
/// Q25. PALINDROME PARTITIONING (all ways to cut `s` into palindromic pieces) and RESTORE IP ADDRESSES (all valid IPv4
/// addresses obtainable by inserting 3 dots into a digit string).
///   "aab" -> [["a","a","b"],["aa","b"]];   "25525511135" -> ["255.255.11.135","255.255.111.35"]
///
/// APPROACH. Palindromes: precompute `pal[i][j]` with an O(n^2) DP (`s[i]==s[j] && pal[i+1][j-1]`), then backtrack over the cut position;
/// brute force = all 2^(n-1) cut masks (the oracle). Worst case O(n 2^n). IPs: backtrack over 4 segments of length 1..=3;
/// a segment is valid iff it has no leading zero (unless exactly "0") and is <= 255; prune on remaining length
/// (`remaining` must be in `[segments_left, 3 * segments_left]`). At most 81 candidates, so O(1).
/// RUST. Slice `&s[start..end]` on ASCII digits. Validate by `parse::<u16>()` plus the leading-zero check; do not trust
/// parse alone because "01" parses as 1.
/// INTERVIEWER IS TESTING: leading zeros, the precomputed palindrome table, pruning by remaining length.
fn palindrome_partitions(s: &str) -> Vec<Vec<String>> {
    fn go(
        start: usize,
        s: &[u8],
        pal: &[Vec<bool>],
        cur: &mut Vec<String>,
        out: &mut Vec<Vec<String>>,
    ) {
        if start == s.len() {
            out.push(cur.clone());
            return;
        }
        for end in start..s.len() {
            if pal[start][end] {
                cur.push(String::from_utf8(s[start..=end].to_vec()).unwrap());
                go(end + 1, s, pal, cur, out);
                cur.pop();
            }
        }
    }
    let b = s.as_bytes();
    let n = b.len();
    let mut pal = vec![vec![false; n]; n];
    for i in (0..n).rev() {
        for j in i..n {
            pal[i][j] = b[i] == b[j] && (j - i < 2 || pal[i + 1][j - 1]);
        }
    }
    let mut out = vec![];
    go(0, b, &pal, &mut vec![], &mut out);
    out
}
fn valid_octet(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 3
        && (seg == "0" || !seg.starts_with('0'))
        && seg.parse::<u16>().is_ok_and(|v| v <= 255)
}
fn restore_ip(s: &str) -> Vec<String> {
    fn go(start: usize, parts: &mut Vec<String>, s: &str, out: &mut Vec<String>) {
        let left = 4 - parts.len();
        let remaining = s.len() - start;
        if remaining < left || remaining > 3 * left {
            return; // prune: cannot fill the remaining segments
        }
        if left == 1 {
            if valid_octet(&s[start..]) {
                parts.push(s[start..].to_string());
                out.push(parts.join("."));
                parts.pop();
            }
            return;
        }
        for len in 1..=3.min(remaining) {
            let seg = &s[start..start + len];
            if valid_octet(seg) {
                parts.push(seg.to_string());
                go(start + len, parts, s, out);
                parts.pop();
            }
        }
    }
    let mut out = vec![];
    if s.len() >= 4 && s.bytes().all(|b| b.is_ascii_digit()) {
        go(0, &mut vec![], s, &mut out);
    }
    out
}
fn q25() {
    let mut rng = Rng::new(25);
    for _ in 0..CASES {
        let s = rng.string("ab", 9);
        let b = s.as_bytes();
        let n = b.len();
        let mut want: BTreeSet<Vec<String>> = BTreeSet::new();
        for mask in 0u32..1 << n.saturating_sub(1) {
            let mut parts = vec![];
            let mut start = 0;
            for i in 0..n {
                if i + 1 == n || mask >> i & 1 == 1 {
                    parts.push(s[start..=i].to_string());
                    start = i + 1;
                }
            }
            if parts.iter().all(|p| p.bytes().eq(p.bytes().rev())) {
                want.insert(parts);
            }
        }
        if n == 0 {
            want.insert(vec![]);
        }
        let got = palindrome_partitions(&s);
        assert_eq!(got.iter().cloned().collect::<BTreeSet<_>>(), want, "{s:?}");
        assert_eq!(got.len(), want.len());
        // IP oracle: try all 3 cut points
        let digits = rng.string("0125", 8);
        let mut ips = BTreeSet::new();
        let len = digits.len();
        for a in 1..len {
            for b2 in a + 1..len {
                for c in b2 + 1..len {
                    let segs = [&digits[..a], &digits[a..b2], &digits[b2..c], &digits[c..]];
                    if segs.iter().all(|x| valid_octet(x)) {
                        ips.insert(segs.join("."));
                    }
                }
            }
        }
        assert_eq!(
            restore_ip(&digits).into_iter().collect::<BTreeSet<_>>(),
            ips,
            "{digits:?}"
        );
    }
    assert_eq!(
        palindrome_partitions("aab"),
        vec![vec!["a", "a", "b"], vec!["aa", "b"]]
    );
    assert_eq!(
        restore_ip("25525511135"),
        vec!["255.255.11.135", "255.255.111.35"]
    );
    assert_eq!(restore_ip("0000"), vec!["0.0.0.0"]);
    assert_eq!(restore_ip("101023").len(), 5);
    assert!(
        restore_ip("010010")
            .iter()
            .all(|ip| !ip.split('.').any(|p| p.len() > 1 && p.starts_with('0')))
    );
}

// ================================================================================================
/// Q27. WORD SEARCH. Does `word` exist in the character grid as a path of horizontally/vertically adjacent cells, using each
/// cell at most once?   board [["A","B","C","E"],["S","F","C","S"],["A","D","E","E"]], "ABCCED" -> true, "ABCB" -> false
///
/// APPROACH. DFS from every cell matching the first letter; mark the current cell as visited by overwriting it with a
/// sentinel (`#`) IN PLACE, recurse into the 4 neighbours, then restore it (unchoose). O(mn * 3^L) worst case: after the
/// first step only 3 directions remain. Pruning: fail fast on a mismatch, count letters first, or search from the
/// rarer end of the word. A separate `visited` matrix works but costs O(mn) space.
/// RUST. Borrowing while mutating: the recursive function takes `&mut Vec<Vec<u8>>` and the cell is read into a local
/// BEFORE the write, so no reference is held across the recursive call. Neighbour coordinates use
/// `r.checked_add_signed(dr)` (returns `None` on underflow) then a `< rows` test; never cast to `i32` and back.
/// INTERVIEWER IS TESTING: restoring the cell on every exit path (including the early `true`), and bounds without underflow.
const DIRS: [(isize, isize); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
fn word_exists(board: &mut Vec<Vec<u8>>, word: &[u8]) -> bool {
    fn dfs(b: &mut Vec<Vec<u8>>, r: usize, c: usize, w: &[u8], k: usize) -> bool {
        if b[r][c] != w[k] {
            return false;
        }
        if k + 1 == w.len() {
            return true;
        }
        let saved = b[r][c];
        b[r][c] = b'#';
        let mut found = false;
        for (dr, dc) in DIRS {
            if let (Some(nr), Some(nc)) = (r.checked_add_signed(dr), c.checked_add_signed(dc))
                && nr < b.len()
                && nc < b[0].len()
                && dfs(b, nr, nc, w, k + 1)
            {
                found = true;
                break;
            }
        }
        b[r][c] = saved; // restore on every path
        found
    }
    if word.is_empty() {
        return true;
    }
    (0..board.len()).any(|r| (0..board[0].len()).any(|c| dfs(board, r, c, word, 0)))
}
fn all_path_strings(g: &[Vec<u8>]) -> HashSet<Vec<u8>> {
    fn go(
        g: &[Vec<u8>],
        r: usize,
        c: usize,
        seen: &mut Vec<Vec<bool>>,
        cur: &mut Vec<u8>,
        out: &mut HashSet<Vec<u8>>,
    ) {
        seen[r][c] = true;
        cur.push(g[r][c]);
        out.insert(cur.clone());
        for (dr, dc) in DIRS {
            if let (Some(nr), Some(nc)) = (r.checked_add_signed(dr), c.checked_add_signed(dc))
                && nr < g.len()
                && nc < g[0].len()
                && !seen[nr][nc]
            {
                go(g, nr, nc, seen, cur, out);
            }
        }
        cur.pop();
        seen[r][c] = false;
    }
    let mut out = HashSet::new();
    for r in 0..g.len() {
        for c in 0..g[0].len() {
            go(
                g,
                r,
                c,
                &mut vec![vec![false; g[0].len()]; g.len()],
                &mut vec![],
                &mut out,
            );
        }
    }
    out
}
fn q27() {
    let mut rng = Rng::new(27);
    for _ in 0..CASES {
        let (m, n) = (1 + rng.below(3), 1 + rng.below(3));
        let grid: Vec<Vec<u8>> = (0..m)
            .map(|_| (0..n).map(|_| b"ab"[rng.below(2)]).collect())
            .collect();
        let paths = all_path_strings(&grid);
        let word = rng.string("ab", 6).into_bytes();
        let mut g2 = grid.clone();
        let want = word.is_empty() || paths.contains(&word);
        assert_eq!(word_exists(&mut g2, &word), want, "{grid:?} {word:?}");
        assert_eq!(g2, grid, "board must be restored after the search");
    }
    let mut board: Vec<Vec<u8>> = ["ABCE", "SFCS", "ADEE"]
        .iter()
        .map(|r| r.bytes().collect())
        .collect();
    assert!(word_exists(&mut board, b"ABCCED"));
    assert!(word_exists(&mut board, b"SEE"));
    assert!(!word_exists(&mut board, b"ABCB"));
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q24", q24), ("Q25", q25), ("Q27", q27)];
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
    fn q24_checks() {
        q24();
    }
    #[test]
    fn q25_checks() {
        q25();
    }
    #[test]
    fn q27_checks() {
        q27();
    }

    // behaviour the header promises
    #[test]
    fn string_backtracking_on_the_classic_inputs() {
        assert_eq!(generate_parentheses(3).len(), 5); // the 3rd Catalan number
        assert_eq!(restore_ip("25525511135").len(), 2);
        assert!(restore_ip("0000").contains(&"0.0.0.0".to_string()));
        assert_eq!(palindrome_partitions("aab").len(), 2);
    }
}
