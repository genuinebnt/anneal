//! RECIPE 4747 (interview): trie interview questions in Rust: search suggestions as you type, word break, T9 keypad words, a spell checker within k edits.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode 1268, 139) and search boxes, keypads and spell checkers.   Run: cargo run --release --example tries_core_typing_and_spelling
//! COMMON USES: search-as-you-type, segmenting text into words, phone keypads, did-you-mean suggestions pruned with a Levenshtein row.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the trie this file borrows)
//! Part 4 of 6 of the core trie questions. Before: tries_core_sums_suffixes_and_top_k.rs (Q8-Q10). Next: tries_core_variants_and_tradeoffs.rs (Q15-Q16).
//!
//! QUESTION BANK
//! Q11. Search suggestions system: after each typed letter, the 3 lexicographically smallest products with that prefix (LeetCode 1268): sorted array vs trie. [Medium] [asked: very common]
//! Q12. Word break: can a string be split into dictionary words? Use a trie to walk (LeetCode 139). [Medium] [asked: very common]
//! Q13. T9 phone keypad: all dictionary words that a digit sequence can spell. [Medium] [asked: occasional]
//! Q14. Spell checker: all dictionary words within edit distance k of a typo, pruning the trie with a Levenshtein row. [Hard] [asked: occasional]

use std::collections::{BTreeSet, HashSet};

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift, random words, a common prefix-set trait and a generic oracle checker.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
/// Lowercase word of length 1..=max_len over the first `alpha` letters (small alphabets force shared prefixes).
fn gen_word(r: &mut Rng, max_len: usize, alpha: usize) -> String {
    let n = 1 + r.range(max_len);
    (0..n)
        .map(|_| (b'a' + r.range(alpha) as u8) as char)
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Borrowed from Q1 (tries_core_questions.rs), where it is explained: `ANode`, `ArrTrie`, `ix`.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct ANode {
    kids: [Option<Box<ANode>>; 26], // derive(Default) works for arrays of length <= 32; `[None; 26]` would not compile
    end: bool,
    pass: usize, // number of stored words that pass through (or end at) this node
}
#[derive(Default)]
struct ArrTrie {
    root: ANode,
}
fn ix(b: u8) -> usize {
    (b - b'a') as usize
}
impl ArrTrie {
    fn find(&self, w: &str) -> Option<&ANode> {
        let mut cur = &self.root;
        for b in w.bytes() {
            cur = cur.kids[ix(b)].as_deref()?;
        }
        Some(cur)
    }
    fn insert(&mut self, w: &str) -> bool {
        if self.search(w) {
            return false;
        }
        let mut cur = &mut self.root;
        cur.pass += 1;
        for b in w.bytes() {
            cur = cur.kids[ix(b)].get_or_insert_with(Default::default);
            cur.pass += 1;
        }
        cur.end = true;
        true
    }
    fn search(&self, w: &str) -> bool {
        self.find(w).is_some_and(|n| n.end)
    }
    fn starts_with(&self, p: &str) -> bool {
        self.find(p).is_some()
    }
    fn count_prefix(&self, p: &str) -> usize {
        self.find(p).map_or(0, |n| n.pass)
    }
    fn delete(&mut self, w: &str) -> bool {
        fn del(node: &mut ANode, w: &[u8]) {
            node.pass -= 1;
            if let Some((&b, rest)) = w.split_first() {
                let c = node.kids[ix(b)].as_mut().unwrap();
                del(c, rest);
                if c.pass == 0 {
                    node.kids[ix(b)] = None; // prune the exhausted branch
                }
            } else {
                node.end = false;
            }
        }
        if !self.search(w) {
            return false;
        }
        del(&mut self.root, w.as_bytes());
        true
    }
    fn nodes(&self) -> usize {
        fn go(n: &ANode) -> usize {
            1 + n.kids.iter().flatten().map(|k| go(k)).sum::<usize>()
        }
        go(&self.root)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Search Suggestions System (LeetCode 1268): after each letter of `search`, return up to 3 lexicographically smallest products
// that start with the typed prefix.
// Approach A (sorted array + binary search): sort once; for each typed prefix, `partition_point(|p| p < prefix)` gives the first candidate and the
// next <= 3 items are checked with `starts_with`. Because the answer range only shrinks as the prefix grows, restart each search from the
// previous lower bound. O(n log n + |search| log n). Approach B (trie): insert all, and DFS in a..z order from the prefix node collecting 3.
// O(total chars) build, O(|search| * (3 * L)) query. A usually wins on memory and simplicity; B wins when you also need other trie features.
// Rust wrinkle: `slice.partition_point` is the stable-Rust lower_bound; do not hand-roll the binary search (off-by-one factory).
// Interviewer is testing: reaching for the sorted array (the "trie is not mandatory" insight) and the monotone lower bound.
// Mistakes: forgetting to sort; checking only the first candidate; returning products shorter than the prefix.
// Follow-ups: products with duplicates; updates (a BTreeSet with `range(prefix..)`); return top 3 by popularity (Q10).
// ---------------------------------------------------------------------------------------------------------------------
fn suggest_sorted(products: &[String], search: &str) -> Vec<Vec<String>> {
    let mut sorted = products.to_vec();
    sorted.sort();
    let (mut lo, mut out) = (0usize, Vec::new());
    for i in 1..=search.len() {
        let prefix = &search[..i];
        lo += sorted[lo..].partition_point(|p| p.as_str() < prefix);
        out.push(
            sorted[lo..]
                .iter()
                .take(3)
                .take_while(|p| p.starts_with(prefix))
                .cloned()
                .collect(),
        );
    }
    out
}
fn suggest_trie(products: &[String], search: &str) -> Vec<Vec<String>> {
    let mut t = ArrTrie::default();
    for p in products {
        t.insert(p);
    }
    fn go(n: &ANode, path: &mut String, out: &mut Vec<String>) {
        if out.len() == 3 {
            return;
        }
        if n.end {
            out.push(path.clone());
        }
        for (i, k) in n.kids.iter().enumerate() {
            if let Some(k) = k {
                path.push((b'a' + i as u8) as char);
                go(k, path, out);
                path.pop();
            }
        }
    }
    (1..=search.len())
        .map(|i| {
            let mut out = Vec::new();
            if let Some(n) = t.find(&search[..i]) {
                go(n, &mut search[..i].to_string(), &mut out);
            }
            out
        })
        .collect()
}
fn q11() {
    let ps: Vec<String> = ["mobile", "mouse", "moneypot", "monitor", "mousepad"]
        .map(String::from)
        .to_vec();
    let want: Vec<Vec<&str>> = vec![
        vec!["mobile", "moneypot", "monitor"],
        vec!["mobile", "moneypot", "monitor"],
        vec!["mouse", "mousepad"],
        vec!["mouse", "mousepad"],
        vec!["mouse", "mousepad"],
    ];
    assert_eq!(suggest_sorted(&ps, "mouse"), want);
    assert_eq!(suggest_trie(&ps, "mouse"), want);
    let mut r = Rng(0xB11B_11B1_1B11_B11B);
    for _ in 0..2000 {
        let set: BTreeSet<String> = (0..r.range(12)).map(|_| gen_word(&mut r, 5, 3)).collect(); // LeetCode: products are distinct
        let ps: Vec<String> = set.iter().rev().cloned().collect(); // unsorted input
        let search = gen_word(&mut r, 6, 3);
        let want: Vec<Vec<String>> = (1..=search.len())
            .map(|i| {
                set.iter()
                    .filter(|p| p.starts_with(&search[..i]))
                    .take(3)
                    .cloned()
                    .collect()
            })
            .collect();
        assert_eq!(suggest_sorted(&ps, &search), want);
        assert_eq!(suggest_trie(&ps, &search), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. Word Break (LeetCode 139): can `s` be segmented into dictionary words?
// Approach: dp[i] = prefix of length i is segmentable. From each reachable i, walk the trie along s[i..]; each time the walk hits a word end at
// j, mark dp[j+1]. The walk stops as soon as the trie edge is missing, so total work is O(n * L) where L = longest word, instead of
// O(n^2) substring-hashes. Space O(n + trie).
// Rust wrinkle: iterate `s.as_bytes()` by index and keep the trie cursor as `&ANode`; `let Some(n) = cur.kids[..].as_deref() else { break }`
// is the tidy early-exit. No substring allocation anywhere.
// Interviewer is testing: DP over positions plus pruning with the trie; recognizing plain recursion is exponential without memoization.
// Mistakes: greedy longest-match (wrong: "aaaaa" with {"aaa","aa"} needs 3+2, and greedy takes 3 then fails the rest of other inputs);
// restarting the trie walk from the root at every character instead of from every reachable boundary.
// Follow-ups: Word Break II (return all sentences, backtracking over the dp); count segmentations (dp of counts); minimum words.
// ---------------------------------------------------------------------------------------------------------------------
fn word_break(s: &str, dict: &[String]) -> bool {
    let mut t = ArrTrie::default();
    for w in dict {
        t.insert(w);
    }
    let b = s.as_bytes();
    let mut dp = vec![false; b.len() + 1];
    dp[0] = true;
    for i in 0..b.len() {
        if !dp[i] {
            continue;
        }
        let mut cur = &t.root;
        for j in i..b.len() {
            let Some(n) = cur.kids[ix(b[j])].as_deref() else {
                break;
            };
            cur = n;
            if cur.end {
                dp[j + 1] = true;
            }
        }
    }
    dp[b.len()]
}
fn q12() {
    let d = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(word_break("leetcode", &d(&["leet", "code"])));
    assert!(word_break("applepenapple", &d(&["apple", "pen"])));
    assert!(!word_break(
        "catsandog",
        &d(&["cats", "dog", "sand", "and", "cat"])
    ));
    assert!(word_break("", &d(&["a"])));
    fn brute(s: &str, set: &HashSet<&str>) -> bool {
        s.is_empty() || (1..=s.len()).any(|k| set.contains(&s[..k]) && brute(&s[k..], set))
    }
    let mut r = Rng(0xC12C_12C1_2C12_C12C);
    for _ in 0..2000 {
        let dict: Vec<String> = (0..1 + r.range(4))
            .map(|_| gen_word(&mut r, 4, 2))
            .collect();
        let s = if r.range(8) == 0 {
            String::new()
        } else {
            gen_word(&mut r, 12, 2)
        };
        let set: HashSet<&str> = dict.iter().map(|x| x.as_str()).collect();
        assert_eq!(word_break(&s, &dict), brute(&s, &set), "{s} {dict:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. T9 phone keypad: given digits like "4663", list the dictionary words they can spell ("good", "home", ...).
// Approach: trie over letters; DFS where each digit expands to its 3-4 letters, following only edges that exist. The trie prunes dead
// letter combinations immediately, versus generating all 4^n strings and hashing each. Alternative: precompute word -> digit string and
// group in a HashMap<String, Vec<String>> (O(1) lookups, but no prefix completion as the user types).
// Rust wrinkle: keypad as `const KEYPAD: [&str; 8]` indexed by digit - 2; an out-of-range digit must be handled (return empty), not panic.
// Interviewer is testing: combining letter-combinations backtracking with a trie for pruning, and the trade-off against the hash grouping.
// Mistakes: indexing with the digit char instead of `digit - b'2'`; forgetting the `end` check (returns prefixes, not words).
// Follow-ups: predictive text (words whose digit string STARTS with the input: end check removed, collect subtree); frequency ranking (Q10).
// ---------------------------------------------------------------------------------------------------------------------
const KEYPAD: [&str; 8] = ["abc", "def", "ghi", "jkl", "mno", "pqrs", "tuv", "wxyz"];
fn t9_digit(c: u8) -> u8 {
    b'2' + KEYPAD
        .iter()
        .position(|k| k.as_bytes().contains(&c))
        .unwrap() as u8
}
fn t9_words(t: &ArrTrie, digits: &str) -> Vec<String> {
    fn go(n: &ANode, d: &[u8], path: &mut String, out: &mut Vec<String>) {
        match d.split_first() {
            None => {
                if n.end {
                    out.push(path.clone());
                }
            }
            Some((&dg, rest)) => {
                let Some(letters) = dg.checked_sub(b'2').and_then(|i| KEYPAD.get(i as usize))
                else {
                    return;
                };
                for c in letters.chars() {
                    if let Some(k) = n.kids[ix(c as u8)].as_deref() {
                        path.push(c);
                        go(k, rest, path, out);
                        path.pop();
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    if !digits.is_empty() {
        go(&t.root, digits.as_bytes(), &mut String::new(), &mut out);
    }
    out.sort();
    out
}
fn q13() {
    let mut t = ArrTrie::default();
    for w in ["good", "home", "gone", "hood", "hoof", "gold"] {
        t.insert(w);
    }
    assert_eq!(
        t9_words(&t, "4663"),
        vec!["gone", "good", "home", "hood", "hoof"]
    );
    assert!(t9_words(&t, "0").is_empty() && t9_words(&t, "").is_empty());
    let mut r = Rng(0x1313_1313_9999_7777);
    for _ in 0..2000 {
        let ws: BTreeSet<String> = (0..1 + r.range(40))
            .map(|_| gen_word(&mut r, 4, 9))
            .collect(); // letters a..i: digits 2,3,4
        let mut t = ArrTrie::default();
        for w in &ws {
            t.insert(w);
        }
        for _ in 0..6 {
            let digits: String = if r.range(2) == 0 {
                ws.iter()
                    .nth(r.range(ws.len()))
                    .unwrap()
                    .bytes()
                    .map(|b| t9_digit(b) as char)
                    .collect()
            } else {
                (0..1 + r.range(4))
                    .map(|_| (b'2' + r.range(3) as u8) as char)
                    .collect()
            };
            let want: Vec<String> = ws
                .iter()
                .filter(|w| {
                    w.len() == digits.len()
                        && w.bytes().zip(digits.bytes()).all(|(c, d)| t9_digit(c) == d)
                })
                .cloned()
                .collect();
            assert_eq!(t9_words(&t, &digits), want, "{digits}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. Spell checker: every dictionary word within edit distance k of a (mis)typed word.
// Approach: DFS the trie carrying one row of the Levenshtein DP table per node (row[j] = distance between the path so far and target[..j]).
// Each child costs O(|target|); prune a subtree as soon as `min(row) > k`, since distances never decrease deeper. This shares the work for
// common prefixes, unlike running the full O(|a||b|) DP against every word. Alternatives: BK-tree, deletion-neighbour hashing (SymSpell).
// Rust wrinkle: the row is a fresh `Vec<usize>` per child (small, short-lived) while `path` is the shared `String` push/pop buffer.
// Interviewer is testing: the DP recurrence inside a DFS, the pruning bound, and edge cases (empty typo, word with k >= length).
// Mistakes: pruning on `row.last()` instead of the row minimum; forgetting the dictionary word ends at the node (`end`) before reporting.
// Follow-ups: transposition (Damerau) distance; ranking suggestions by frequency; fuzzy autocomplete (prefix distance: report at any node).
// ---------------------------------------------------------------------------------------------------------------------
fn within_edits(t: &ArrTrie, target: &str, k: usize) -> Vec<String> {
    fn go(
        n: &ANode,
        tg: &[u8],
        prev: &[usize],
        path: &mut String,
        k: usize,
        out: &mut Vec<String>,
    ) {
        if n.end && prev[tg.len()] <= k {
            out.push(path.clone());
        }
        if *prev.iter().min().unwrap() > k {
            return;
        }
        for (i, kid) in n.kids.iter().enumerate() {
            let Some(kid) = kid else { continue };
            let ch = b'a' + i as u8;
            let mut row = vec![prev[0] + 1];
            for j in 1..=tg.len() {
                let cost = usize::from(tg[j - 1] != ch);
                row.push((prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost));
            }
            path.push(ch as char);
            go(kid, tg, &row, path, k, out);
            path.pop();
        }
    }
    let first: Vec<usize> = (0..=target.len()).collect();
    let mut out = Vec::new();
    go(
        &t.root,
        target.as_bytes(),
        &first,
        &mut String::new(),
        k,
        &mut out,
    );
    out.sort();
    out
}
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
    }
    d[a.len()][b.len()]
}
fn q14() {
    let mut t = ArrTrie::default();
    for w in ["hello", "help", "hell", "shell", "world"] {
        t.insert(w);
    }
    assert_eq!(within_edits(&t, "helo", 1), vec!["hell", "hello", "help"]);
    assert_eq!(within_edits(&t, "hello", 0), vec!["hello"]);
    let mut r = Rng(0x1414_AAAA_1414_BBBB);
    for _ in 0..2000 {
        let ws: BTreeSet<String> = (0..1 + r.range(25))
            .map(|_| gen_word(&mut r, 6, 3))
            .collect();
        let mut t = ArrTrie::default();
        for w in &ws {
            t.insert(w);
        }
        let target = if r.range(10) == 0 {
            String::new()
        } else {
            gen_word(&mut r, 6, 3)
        };
        let k = r.range(3);
        let want: Vec<String> = ws
            .iter()
            .filter(|w| edit_distance(w, &target) <= k)
            .cloned()
            .collect();
        assert_eq!(within_edits(&t, &target, k), want, "{target} k={k}");
    }
}

fn main() {
    q11();
    println!("Q11: ok");
    q12();
    println!("Q12: ok");
    q13();
    println!("Q13: ok");
    q14();
    println!("Q14: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(ws: &[&str]) -> Vec<String> {
        ws.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn word_break_and_edit_distance_examples() {
        assert!(word_break("leetcode", &words(&["leet", "code"])));
        assert!(!word_break(
            "catsandog",
            &words(&["cats", "dog", "sand", "and", "cat"])
        ));
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
