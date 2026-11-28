//! RECIPE 4703 (interview): sliding windows and palindromes: longest unique substring, Minimum Window, character replacement, Manacher.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; growing and shrinking a window with a counter, and expanding around a centre.   Run: cargo run --release --example strings_sliding_window_questions
//! COMMON USES: phone screens and on-sites, log and text search, rate and quota windows, DNA and text analysis.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q15. Longest Substring Without Repeating Characters (sliding window). [Medium] [asked: very common]
//! Q16. Minimum Window Substring (sliding window with a need counter). [Hard] [asked: very common]
//! Q17. Longest Repeating Character Replacement and Permutation in String. [Medium] [asked: common]
//! Q18. Longest Palindromic Substring (expand around centre and Manacher) and Palindromic Substrings count. [Medium] [asked: very common]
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

use std::collections::{HashMap, HashSet};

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
/// Q15. LONGEST SUBSTRING WITHOUT REPEATING CHARACTERS.   "abcabcbb" -> 3;  "bbbbb" -> 1;  "pwwkew" -> 3
///
/// APPROACH. Brute force: every substring with a set, O(n^2)-O(n^3). SLIDING WINDOW: keep `start` of the window;
/// remember the last index of each byte; when `s[i]` was last seen at or after `start`, jump `start` to
/// `last + 1`. O(n) time, O(alphabet) space. Pattern: variable-size sliding window with a jump.
/// RUST. WRINKLE: strings are UTF-8. `s.as_bytes()` is right for ASCII; for Unicode iterate `s.chars()` (or grapheme
/// clusters, which need a crate) and key a `HashMap<char, usize>`. Never `s[i]` index a `String`. Store last-seen
/// as `Option<usize>` (or index + 1) so index 0 is not confused with "unseen".
/// INTERVIEWER IS TESTING: the `last >= start` guard (forgetting it lets old positions shrink the window), and
/// byte-vs-char awareness.
fn longest_unique_substring(s: &str) -> usize {
    let mut last: [Option<usize>; 256] = [None; 256];
    let (mut start, mut best) = (0, 0);
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if let Some(p) = last[b as usize]
            && p >= start
        {
            start = p + 1;
        }
        last[b as usize] = Some(i);
        best = best.max(i + 1 - start);
    }
    best
}
fn longest_unique_substring_chars(s: &str) -> usize {
    let mut last: HashMap<char, usize> = HashMap::new();
    let (mut start, mut best) = (0, 0);
    for (i, c) in s.chars().enumerate() {
        if let Some(&p) = last.get(&c) {
            start = start.max(p + 1);
        }
        last.insert(c, i);
        best = best.max(i + 1 - start);
    }
    best
}
fn q15() {
    let mut rng = Rng::new(15);
    for _ in 0..CASES {
        let s = rng.string("abcd", 12);
        let b = s.as_bytes();
        let mut want = 0;
        for l in 0..b.len() {
            for r in l..b.len() {
                let uniq: HashSet<u8> = b[l..=r].iter().copied().collect();
                if uniq.len() == r - l + 1 {
                    want = want.max(r - l + 1);
                }
            }
        }
        assert_eq!(longest_unique_substring(&s), want, "{s:?}");
        assert_eq!(longest_unique_substring_chars(&s), want);
    }
    assert_eq!(longest_unique_substring("pwwkew"), 3);
    assert_eq!(longest_unique_substring("abba"), 2); // the guard case: 'a' last seen BEFORE start
    assert_eq!(longest_unique_substring_chars("aé€éb"), 3); // "é€" then "€éb"
}

// ================================================================================================
/// Q16. MINIMUM WINDOW SUBSTRING. Smallest substring of `s` containing every character of `t` with multiplicity;
/// "" if none.   s = "ADOBECODEBANC", t = "ABC" -> "BANC"
///
/// APPROACH. Brute force: all substrings, check coverage, O(n^2 * m). SLIDING WINDOW: `need[c]` counts how many
/// more copies of c are required (can go negative = surplus) and `missing` = total still required. Extend `right`
/// (decrement need, and missing if it was positive), then while `missing == 0` record the window and shrink `left`
/// (increment need; if it becomes positive, missing rises). O(n + m), O(alphabet).
/// RUST. Return `Option<&str>` borrowing from `s` (zero copies); byte-slice `&s[l..r]` is safe here only because
/// the alphabet is ASCII (`is_ascii` guard in real code). `t` empty -> return the empty window up front.
/// INTERVIEWER IS TESTING: expand/shrink loop structure, handling duplicates in t, and leftmost tie-breaking.
fn min_window<'a>(s: &'a str, t: &str) -> Option<&'a str> {
    if t.is_empty() {
        return Some(&s[..0]);
    }
    let sb = s.as_bytes();
    let mut need = [0i32; 256];
    for b in t.bytes() {
        need[b as usize] += 1;
    }
    let (mut missing, mut l) = (t.len(), 0);
    let mut best: Option<(usize, usize)> = None;
    for r in 0..sb.len() {
        if need[sb[r] as usize] > 0 {
            missing -= 1;
        }
        need[sb[r] as usize] -= 1;
        while missing == 0 {
            if best.is_none_or(|(bl, br)| r + 1 - l < br - bl) {
                best = Some((l, r + 1));
            }
            need[sb[l] as usize] += 1;
            if need[sb[l] as usize] > 0 {
                missing += 1;
            }
            l += 1;
        }
    }
    best.map(|(l, r)| &s[l..r])
}
fn min_window_brute<'a>(s: &'a str, t: &str) -> Option<&'a str> {
    for len in t.len()..=s.len() {
        for st in 0..=s.len() - len {
            let w = &s[st..st + len];
            let mut cnt: HashMap<u8, i32> = HashMap::new();
            for b in w.bytes() {
                *cnt.entry(b).or_insert(0) += 1;
            }
            if t.bytes().all(|b| {
                let e = cnt.entry(b).or_insert(0);
                *e -= 1;
                *e >= 0
            }) {
                return Some(w);
            }
        }
    }
    None
}
fn q16() {
    let mut rng = Rng::new(16);
    for _ in 0..CASES {
        let s = rng.string("abc", 10);
        let t = rng.string("abc", 4);
        assert_eq!(min_window(&s, &t), min_window_brute(&s, &t), "{s:?} {t:?}");
    }
    assert_eq!(min_window("ADOBECODEBANC", "ABC"), Some("BANC"));
    assert_eq!(min_window("a", "aa"), None);
}

// ================================================================================================
/// Q17. LONGEST REPEATING CHARACTER REPLACEMENT (replace at most k letters to get the longest run of one letter)
/// and PERMUTATION IN STRING (does `s2` contain a permutation of `s1`?).
///   "AABABBA", k = 1 -> 4;   s1 = "ab", s2 = "eidbaooo" -> true
///
/// APPROACH. Replacement: a window is valid when `len - max_freq <= k`. Slide `right`; if invalid, advance `left`
/// by ONE (the window never shrinks, it just slides), which is correct because `max_freq` only needs to be
/// historic: the answer only grows when a truly better frequency appears. O(n), O(26). Permutation: FIXED-size
/// window of `s1.len()`, maintain counts difference; compare in O(26) per step (or track a `matches` counter).
/// Brute: every window sorted and compared, O(n * m log m).
/// RUST. Counts as `[usize; 26]`; compare arrays directly with `==`. `(r + 1 - l) - maxf` cannot underflow
/// because the window length is never smaller than any historic max frequency.
/// INTERVIEWER IS TESTING: the non-shrinking window argument; the fixed window for permutations.
fn character_replacement(s: &str, k: usize) -> usize {
    let b = s.as_bytes();
    let (mut cnt, mut l, mut maxf, mut best) = ([0usize; 26], 0, 0, 0);
    for r in 0..b.len() {
        let i = (b[r] - b'A') as usize;
        cnt[i] += 1;
        maxf = maxf.max(cnt[i]);
        if r + 1 - l - maxf > k {
            cnt[(b[l] - b'A') as usize] -= 1;
            l += 1;
        }
        best = best.max(r + 1 - l);
    }
    best
}
fn check_inclusion(s1: &str, s2: &str) -> bool {
    let (a, b) = (s1.as_bytes(), s2.as_bytes());
    if a.len() > b.len() {
        return false;
    }
    let (mut ca, mut cb) = ([0i32; 26], [0i32; 26]);
    for i in 0..a.len() {
        ca[(a[i] - b'a') as usize] += 1;
        cb[(b[i] - b'a') as usize] += 1;
    }
    if ca == cb {
        return true;
    }
    for i in a.len()..b.len() {
        cb[(b[i] - b'a') as usize] += 1;
        cb[(b[i - a.len()] - b'a') as usize] -= 1;
        if ca == cb {
            return true;
        }
    }
    false
}
fn q17() {
    let mut rng = Rng::new(17);
    for _ in 0..CASES {
        let s = rng.string("ABC", 11);
        let k = rng.below(4);
        let b = s.as_bytes();
        let mut want = 0;
        for l in 0..b.len() {
            for r in l..b.len() {
                let mut c = [0usize; 3];
                b[l..=r].iter().for_each(|&x| c[(x - b'A') as usize] += 1);
                if r - l + 1 - c.iter().max().unwrap() <= k {
                    want = want.max(r - l + 1);
                }
            }
        }
        assert_eq!(character_replacement(&s, k), want, "{s:?} k={k}");
        let (p, t) = (rng.string("abc", 3), rng.string("abc", 9));
        let mut ps: Vec<u8> = p.bytes().collect();
        ps.sort_unstable();
        let want = t.len() >= p.len()
            && (0..=t.len() - p.len()).any(|i| {
                let mut w: Vec<u8> = t.as_bytes()[i..i + p.len()].to_vec();
                w.sort_unstable();
                w == ps
            });
        assert_eq!(check_inclusion(&p, &t), want, "{p:?} in {t:?}");
    }
    assert_eq!(character_replacement("AABABBA", 1), 4);
    assert!(check_inclusion("ab", "eidbaooo"));
    assert!(!check_inclusion("ab", "eidboaoo"));
}

// ================================================================================================
/// Q18. LONGEST PALINDROMIC SUBSTRING, and COUNT PALINDROMIC SUBSTRINGS.   "babad" -> "bab"/"aba";  "aaa" -> 6 substrings
///
/// APPROACH. Brute force O(n^3) (check every substring). DP table O(n^2) time and space. EXPAND AROUND CENTRE:
/// 2n-1 centres (n odd, n-1 even), expand while the ends match: O(n^2) time, O(1) space; the count question
/// just adds every successful expansion. MANACHER: reuse mirrored radii inside the rightmost palindrome so the
/// total work is linear, O(n) time, O(n) space; `d1[i]` = number of odd palindromes centred at i, `d2[i]` = number
/// of even palindromes centred between i-1 and i. Then count = sum(d1) + sum(d2).
/// RUST. Expanding downwards with `usize` underflows at 0: use `isize` for the left cursor (or `checked_sub`).
/// Work on `&[u8]` for ASCII; for Unicode collect `Vec<char>` first. Return `(start, len)` and slice once.
/// INTERVIEWER IS TESTING: do you check both odd and even centres; do you know Manacher exists (rarely required).
fn longest_pal_expand(s: &[u8]) -> (usize, usize) {
    let n = s.len() as isize;
    let (mut best_start, mut best_len) = (0, 0);
    for c in 0..n {
        for (mut l, mut r) in [(c, c), (c, c + 1)] {
            while l >= 0 && r < n && s[l as usize] == s[r as usize] {
                l -= 1;
                r += 1;
            }
            let len = (r - l - 1) as usize;
            if len > best_len {
                (best_start, best_len) = ((l + 1) as usize, len);
            }
        }
    }
    (best_start, best_len)
}
fn count_palindromes(s: &[u8]) -> usize {
    let n = s.len() as isize;
    let mut total = 0;
    for c in 0..n {
        for (mut l, mut r) in [(c, c), (c, c + 1)] {
            while l >= 0 && r < n && s[l as usize] == s[r as usize] {
                total += 1;
                l -= 1;
                r += 1;
            }
        }
    }
    total
}
fn manacher(s: &[u8]) -> (Vec<usize>, Vec<usize>) {
    let n = s.len() as i64;
    let (mut d1, mut d2) = (vec![0usize; s.len()], vec![0usize; s.len()]);
    let (mut l, mut r) = (0i64, -1i64);
    for i in 0..n {
        let mut k = if i > r {
            1
        } else {
            (d1[(l + r - i) as usize] as i64).min(r - i + 1)
        };
        while i + k < n && i - k >= 0 && s[(i + k) as usize] == s[(i - k) as usize] {
            k += 1;
        }
        d1[i as usize] = k as usize;
        if i + k - 1 > r {
            (l, r) = (i - k + 1, i + k - 1);
        }
    }
    let (mut l, mut r) = (0i64, -1i64);
    for i in 0..n {
        let mut k = if i > r {
            0
        } else {
            (d2[(l + r - i + 1) as usize] as i64).min(r - i + 1)
        };
        while i + k < n && i - k > 0 && s[(i + k) as usize] == s[(i - k - 1) as usize] {
            k += 1;
        }
        d2[i as usize] = k as usize;
        if i + k - 1 > r {
            (l, r) = (i - k, i + k - 1);
        }
    }
    (d1, d2)
}
fn longest_pal_manacher(s: &[u8]) -> (usize, usize) {
    let (d1, d2) = manacher(s);
    let (mut start, mut len) = (0, 0);
    for i in 0..s.len() {
        if 2 * d1[i] - 1 > len {
            (start, len) = (i + 1 - d1[i], 2 * d1[i] - 1);
        }
        if 2 * d2[i] > len {
            (start, len) = (i - d2[i], 2 * d2[i]);
        }
    }
    (start, len)
}
fn is_pal(s: &[u8]) -> bool {
    s.iter().eq(s.iter().rev())
}
fn q18() {
    let mut rng = Rng::new(18);
    for _ in 0..CASES {
        let s = rng.string("ab", 14);
        let b = s.as_bytes();
        let (mut want_len, mut want_cnt) = (0, 0);
        for l in 0..b.len() {
            for r in l..b.len() {
                if is_pal(&b[l..=r]) {
                    want_cnt += 1;
                    want_len = want_len.max(r - l + 1);
                }
            }
        }
        for (st, len) in [longest_pal_expand(b), longest_pal_manacher(b)] {
            assert_eq!(len, want_len, "{s:?}");
            assert!(is_pal(&b[st..st + len]));
        }
        assert_eq!(count_palindromes(b), want_cnt);
        let (d1, d2) = manacher(b);
        assert_eq!(
            d1.iter().sum::<usize>() + d2.iter().sum::<usize>(),
            want_cnt
        );
    }
    let (st, len) = longest_pal_expand(b"babad");
    assert_eq!(&b"babad"[st..st + len], b"bab");
    assert_eq!(count_palindromes(b"aaa"), 6);
}

fn main() {
    let qs: [(&str, fn()); 4] = [("Q15", q15), ("Q16", q16), ("Q17", q17), ("Q18", q18)];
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
    fn q15_checks() {
        q15();
    }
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

    // behaviour the header promises
    #[test]
    fn windows_on_the_classic_inputs() {
        assert_eq!(longest_unique_substring("abcabcbb"), 3);
        assert_eq!(min_window("ADOBECODEBANC", "ABC"), Some("BANC"));
        assert_eq!(min_window("a", "aa"), None);
        assert!(check_inclusion("ab", "eidbaooo"));
    }
    #[test]
    fn every_single_letter_is_a_palindrome() {
        assert_eq!(count_palindromes(b"aaa"), 6);
        assert_eq!(count_palindromes(b"abc"), 3);
    }
}
