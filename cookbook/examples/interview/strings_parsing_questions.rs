//! RECIPE 4704 (interview): parsing and building strings: Valid Palindrome, atoi, Roman numerals, KMP strStr, reverse words, encode and decode.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; parsing text by hand without panics, overflow or broken UTF-8.   Run: cargo run --release --example strings_parsing_questions
//! COMMON USES: phone screens and on-sites, input validation, config and protocol parsing, wire formats.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q19. Valid Palindrome and String to Integer (atoi) with every edge case. [Medium] [asked: very common]
//! Q20. Integer to Roman and Roman to Integer. [Medium] [asked: common]
//! Q21. Longest Common Prefix, implement strStr (KMP), Reverse Words in a String, Encode and Decode Strings. [Medium] [asked: common]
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

// Copied from Q18 (strings_sliding_window_questions.rs) so this file runs on its own.
fn is_pal(s: &[u8]) -> bool {
    s.iter().eq(s.iter().rev())
}

// ================================================================================================
/// Q19. VALID PALINDROME (ignore case and non-alphanumerics) and STRING TO INTEGER (atoi).
///   "A man, a plan, a canal: Panama" -> true;   atoi: "   -042" -> -42, "4193 with words" -> 4193,
///   "words and 987" -> 0, "-91283472332" -> -2147483648 (clamped), "+-12" -> 0
///
/// APPROACH. Palindrome: two pointers from both ends, skipping non-alphanumerics, comparing case-insensitively;
/// O(n) time O(1) space (versus filter + reverse, O(n) space). atoi: (1) skip leading spaces, (2) optional single
/// sign, (3) read digits until the first non-digit, (4) clamp to i32 on overflow, never wrap. Detect overflow
/// BEFORE it happens: accumulate in the sign's direction with `checked_mul`/`checked_add`/`checked_sub` so
/// `i32::MIN` (whose magnitude does not fit in positive i32) works without special cases.
/// RUST. `char::is_alphanumeric` is Unicode-aware, `u8::is_ascii_alphanumeric` is not: say which you mean. Keep the
/// right cursor exclusive to avoid `usize` underflow. Do not use `s.parse::<i32>()` for atoi: it rejects trailing text.
/// INTERVIEWER IS TESTING: the full edge-case list above, and overflow handled without a bigger integer type.
fn is_palindrome_ascii(s: &str) -> bool {
    let b = s.as_bytes();
    let (mut l, mut r) = (0, b.len());
    while l < r {
        if !b[l].is_ascii_alphanumeric() {
            l += 1;
        } else if !b[r - 1].is_ascii_alphanumeric() {
            r -= 1;
        } else if !b[l].eq_ignore_ascii_case(&b[r - 1]) {
            return false;
        } else {
            l += 1;
            r -= 1;
        }
    }
    true
}
fn is_palindrome_unicode(s: &str) -> bool {
    let v: Vec<char> = s
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    v.iter().eq(v.iter().rev())
}
fn my_atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut acc: i32 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        let d = (b[i] - b'0') as i32;
        let next = acc.checked_mul(10).and_then(|v| {
            if neg {
                v.checked_sub(d)
            } else {
                v.checked_add(d)
            }
        });
        match next {
            Some(v) => acc = v,
            None => return if neg { i32::MIN } else { i32::MAX },
        }
        i += 1;
    }
    acc
}
fn atoi_oracle(s: &str) -> i32 {
    let t = s.trim_start_matches(' ');
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return 0;
    }
    let v: i128 = if digits.len() > 30 {
        i128::MAX / 2
    } else {
        digits.parse().unwrap()
    };
    (if neg { -v } else { v }).clamp(i32::MIN as i128, i32::MAX as i128) as i32
}
fn q19() {
    let mut rng = Rng::new(19);
    for _ in 0..CASES {
        let s = rng.string("aAb1 ,:", 9);
        let cleaned: Vec<u8> = s
            .bytes()
            .filter(|b| b.is_ascii_alphanumeric())
            .map(|b| b.to_ascii_lowercase())
            .collect();
        assert_eq!(is_palindrome_ascii(&s), is_pal(&cleaned), "{s:?}");
        assert_eq!(is_palindrome_unicode(&s), is_pal(&cleaned));
        let t = rng.string("  +-0123456789a", 16);
        assert_eq!(my_atoi(&t), atoi_oracle(&t), "{t:?}");
    }
    assert!(is_palindrome_ascii("A man, a plan, a canal: Panama"));
    assert!(!is_palindrome_ascii("race a car"));
    assert!(is_palindrome_ascii(" ")); // empty after filtering
    assert!(is_palindrome_unicode("Éa, aé"));
    for (s, want) in [
        ("   -042", -42),
        ("4193 with words", 4193),
        ("words and 987", 0),
        ("-91283472332", i32::MIN),
        ("91283472332", i32::MAX),
        ("2147483647", i32::MAX),
        ("2147483648", i32::MAX),
        ("-2147483648", i32::MIN),
        ("-2147483649", i32::MIN),
        ("+-12", 0),
        ("00000-42a1", 0),
        ("", 0),
        ("+", 0),
        ("  +0 123", 0),
    ] {
        assert_eq!(my_atoi(s), want, "{s:?}");
    }
}

// ================================================================================================
/// Q20. INTEGER TO ROMAN and ROMAN TO INTEGER (1..=3999).   1994 <-> "MCMXCIV";  58 <-> "LVIII"
///
/// APPROACH. Int to roman: GREEDY over a descending table that INCLUDES the subtractive pairs
/// (900 CM, 400 CD, 90 XC, 40 XL, 9 IX, 4 IV); repeatedly take the largest value that fits. O(1) (bounded
/// output). Roman to int: scan left to right; if the current symbol is smaller than the NEXT one, subtract it,
/// else add it. O(n). Pattern: greedy with a table, local comparison rule.
/// RUST. Table as `[(u32, &str); 13]` const; build with `String::push_str`. Bounds-check `i + 1 < n` before peeking.
/// INTERVIEWER IS TESTING: that you put subtractive pairs IN the table (avoids special-case code) and the look-ahead.
const ROMAN: [(u32, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];
fn int_to_roman(mut n: u32) -> String {
    let mut s = String::new();
    for &(v, sym) in &ROMAN {
        while n >= v {
            s.push_str(sym);
            n -= v;
        }
    }
    s
}
fn roman_to_int(s: &str) -> i32 {
    let val = |c: u8| match c {
        b'I' => 1,
        b'V' => 5,
        b'X' => 10,
        b'L' => 50,
        b'C' => 100,
        b'D' => 500,
        b'M' => 1000,
        _ => 0,
    };
    let b = s.as_bytes();
    let mut total = 0;
    for i in 0..b.len() {
        let v = val(b[i]);
        if i + 1 < b.len() && v < val(b[i + 1]) {
            total -= v
        } else {
            total += v
        }
    }
    total
}
fn roman_oracle(s: &str) -> i32 {
    // independent method: rewrite subtractive pairs additively, then just sum the symbols
    let t = s
        .replace("CM", "DCCCC")
        .replace("CD", "CCCC")
        .replace("XC", "LXXXX")
        .replace("XL", "XXXX")
        .replace("IX", "VIIII")
        .replace("IV", "IIII");
    t.bytes()
        .map(|c| {
            ROMAN
                .iter()
                .find(|(_, sym)| sym.len() == 1 && sym.as_bytes()[0] == c)
                .unwrap()
                .0 as i32
        })
        .sum()
}
fn q20() {
    for n in 1..=3999u32 {
        let r = int_to_roman(n);
        assert_eq!(roman_to_int(&r), n as i32, "{r}");
        assert_eq!(roman_oracle(&r), n as i32);
    }
    assert_eq!(int_to_roman(1994), "MCMXCIV");
    assert_eq!(int_to_roman(58), "LVIII");
    assert_eq!(roman_to_int("MCMXCIV"), 1994);
}

// ================================================================================================
/// Q21. STRING UTILITIES: LONGEST COMMON PREFIX; implement strStr (KMP); REVERSE WORDS IN A STRING (trim and
/// collapse spaces); ENCODE AND DECODE STRINGS (a list of strings <-> one string, any content).
///   ["flower","flow","flight"] -> "fl";  strStr("sadbutsad","sad") -> 0;  "  hello   world " -> "world hello"
///
/// APPROACH. LCP: take the first string as the candidate and shorten it against each other string,
/// O(total chars); horizontal vs vertical scan are both fine. strStr: brute force O(n*m); KMP computes a
/// failure (prefix) function so the text pointer never moves backwards: O(n + m). Reverse words: split on
/// whitespace and reverse (O(n) extra) or in place: collapse spaces, reverse the whole thing, then reverse each
/// word. Encode/decode: LENGTH-PREFIX each string (`5#hello`), never rely on a delimiter that can occur in the data.
/// RUST. `split_whitespace().rev()` handles every whitespace run for free. Lengths are BYTE lengths (`str::len`), so
/// slicing at the decoded offsets is always on a char boundary even for non-ASCII payloads. LCP must cut at a
/// char boundary: sum `len_utf8` of the matched chars rather than counting chars.
/// INTERVIEWER IS TESTING: empty list vs a list with one empty string, delimiter in payload, KMP failure-function logic.
fn longest_common_prefix(strs: &[&str]) -> String {
    let Some(first) = strs.first() else {
        return String::new();
    };
    let mut prefix: &str = first;
    for s in &strs[1..] {
        let common: usize = prefix
            .chars()
            .zip(s.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        prefix = &prefix[..common];
    }
    prefix.to_string()
}
fn prefix_function(p: &[u8]) -> Vec<usize> {
    let mut pi = vec![0; p.len()];
    for i in 1..p.len() {
        let mut k = pi[i - 1];
        while k > 0 && p[i] != p[k] {
            k = pi[k - 1];
        }
        if p[i] == p[k] {
            k += 1;
        }
        pi[i] = k;
    }
    pi
}
fn str_str(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() {
        return Some(0);
    }
    let pi = prefix_function(n);
    let mut k = 0;
    for (i, &c) in h.iter().enumerate() {
        while k > 0 && c != n[k] {
            k = pi[k - 1];
        }
        if c == n[k] {
            k += 1;
        }
        if k == n.len() {
            return Some(i + 1 - k);
        }
    }
    None
}
fn reverse_words_inplace(s: &str) -> String {
    let mut b: Vec<u8> = Vec::with_capacity(s.len());
    for &c in s.as_bytes() {
        // collapse runs of spaces and drop leading ones while copying
        if c != b' ' || b.last().is_some_and(|&p| p != b' ') {
            b.push(c);
        }
    }
    if b.last() == Some(&b' ') {
        b.pop();
    }
    b.reverse();
    let mut start = 0;
    for i in 0..=b.len() {
        if i == b.len() || b[i] == b' ' {
            b[start..i].reverse();
            start = i + 1;
        }
    }
    String::from_utf8(b).unwrap()
}
fn encode(strs: &[String]) -> String {
    let mut out = String::new();
    for s in strs {
        out.push_str(&s.len().to_string());
        out.push('#');
        out.push_str(s);
    }
    out
}
fn decode(s: &str) -> Vec<String> {
    let (b, mut i, mut out) = (s.as_bytes(), 0, vec![]);
    while i < b.len() {
        let hash = i + b[i..].iter().position(|&c| c == b'#').unwrap();
        let len: usize = s[i..hash].parse().unwrap();
        out.push(s[hash + 1..hash + 1 + len].to_string());
        i = hash + 1 + len;
    }
    out
}
fn q21() {
    let mut rng = Rng::new(21);
    for _ in 0..CASES {
        let words: Vec<String> = (0..rng.below(4)).map(|_| rng.string("ab", 5)).collect();
        let refs: Vec<&str> = words.iter().map(String::as_str).collect();
        let want = if refs.is_empty() {
            String::new()
        } else {
            (0..=refs[0].len())
                .rev()
                .map(|l| &refs[0][..l])
                .find(|p| refs.iter().all(|w| w.starts_with(p)))
                .unwrap()
                .to_string()
        };
        assert_eq!(longest_common_prefix(&refs), want);
        let (h, n) = (rng.string("ab", 14), rng.string("ab", 5));
        assert_eq!(str_str(&h, &n), h.find(&n), "{h:?} {n:?}");
        let sentence = rng.string("ab  ", 14);
        assert_eq!(
            reverse_words_inplace(&sentence),
            sentence
                .split_whitespace()
                .rev()
                .collect::<Vec<_>>()
                .join(" "),
            "{sentence:?}"
        );
        let list: Vec<String> = (0..rng.below(5)).map(|_| rng.string("#1a é", 6)).collect();
        assert_eq!(decode(&encode(&list)), list, "{list:?}");
    }
    assert_eq!(longest_common_prefix(&["flower", "flow", "flight"]), "fl");
    assert_eq!(longest_common_prefix(&["dog", "car"]), "");
    assert_eq!(longest_common_prefix(&["é1", "é2"]), "é");
    assert_eq!(decode(&encode(&[String::new()])), vec![String::new()]);
    assert_eq!(decode(&encode(&[])), Vec::<String>::new());
    assert_eq!(prefix_function(b"aabaaab"), vec![0, 1, 0, 1, 2, 2, 3]);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q19", q19), ("Q20", q20), ("Q21", q21)];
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
    fn q19_checks() {
        q19();
    }
    #[test]
    fn q20_checks() {
        q20();
    }
    #[test]
    fn q21_checks() {
        q21();
    }

    // behaviour the header promises
    #[test]
    fn atoi_clamps_and_stops_at_the_first_non_digit() {
        assert_eq!(my_atoi("  -42"), -42);
        assert_eq!(my_atoi("91283472332"), i32::MAX);
        assert_eq!(my_atoi("-91283472332"), i32::MIN);
        assert_eq!(my_atoi("words 987"), 0);
    }
    #[test]
    fn roman_and_encode_round_trip() {
        assert_eq!(roman_to_int(&int_to_roman(1994)), 1994);
        let v = vec!["4#ab".to_string(), String::new(), "#".to_string()];
        assert_eq!(decode(&encode(&v)), v);
    }
}
