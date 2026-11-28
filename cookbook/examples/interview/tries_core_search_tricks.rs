//! RECIPE 4745 (interview): trie interview questions in Rust: '.' wildcards, longest common prefix, replace words with their roots, the longest word built letter by letter.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode 211, 14, 648, 720) and any code that searches words by pattern or by prefix.   Run: cargo run --release --example tries_core_search_tricks
//! COMMON USES: pattern search with wildcards, shortest-prefix lookups, prefix-closed word sets, deciding when a trie is not needed.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the trie this file borrows)
//! Part 2 of 6 of the core trie questions. Before: tries_core_questions.rs (Q1-Q3). Next: tries_core_sums_suffixes_and_top_k.rs (Q8-Q10).
//!
//! QUESTION BANK
//! Q4. Add and search words where '.' matches any single letter (LeetCode 211). [Medium] [asked: very common]
//! Q5. Longest common prefix of a set of words (LeetCode 14): is a trie the right tool? [Easy] [asked: very common]
//! Q6. Replace every word in a sentence with the shortest dictionary root that prefixes it (LeetCode 648). [Medium] [asked: common]
//! Q7. Longest word in a dictionary that can be built one character at a time from other words (LeetCode 720). [Medium] [asked: common]

use std::collections::HashSet;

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
// Q4. Add and search words with '.' wildcards (LeetCode 211).
// Approach: insert is the plain trie; search recurses: a letter follows one edge, '.' branches into every child. Time O(|w|) without
// wildcards, worst case O(26^k * ...) with k dots (bounded by the trie size). Prune early: a missing edge returns false immediately.
// Rust wrinkle: recursion over `&ANode` with a `&[u8]` pattern slice (split_first) is clean and needs no mutation or clones; `iter().flatten()`
// walks only the present children of an `[Option<Box<_>>; 26]`.
// Interviewer is testing: recursion over a trie, the branching factor of '.', handling a pattern that ends on a '.' (needs `end`).
// Mistakes: returning true when the pattern is exhausted without checking `end`; treating '.' as "skip one level" without trying children.
// Follow-ups: '*' (zero or more) needs DP/memo on (node, pattern index); wildcard-only prefix queries; regex-lite matching.
// ---------------------------------------------------------------------------------------------------------------------
fn search_wild(node: &ANode, pat: &[u8]) -> bool {
    match pat.split_first() {
        None => node.end,
        Some((b'.', rest)) => node.kids.iter().flatten().any(|k| search_wild(k, rest)),
        Some((&b, rest)) => node.kids[ix(b)]
            .as_deref()
            .is_some_and(|k| search_wild(k, rest)),
    }
}
fn wild_match(word: &str, pat: &str) -> bool {
    word.len() == pat.len()
        && word
            .bytes()
            .zip(pat.bytes())
            .all(|(w, p)| p == b'.' || p == w)
}
fn q4() {
    let mut t = ArrTrie::default();
    for w in ["bad", "dad", "mad"] {
        t.insert(w);
    }
    assert!(
        !search_wild(&t.root, b"pad")
            && search_wild(&t.root, b"bad")
            && search_wild(&t.root, b".ad")
    );
    assert!(
        search_wild(&t.root, b"b..")
            && !search_wild(&t.root, b"b.")
            && !search_wild(&t.root, b"..d.")
    );
    let mut r = Rng(0x4444_0000_1111_2222);
    for _ in 0..2000 {
        let mut t = ArrTrie::default();
        let ws: Vec<String> = (0..10).map(|_| gen_word(&mut r, 5, 3)).collect();
        for w in &ws {
            t.insert(w);
        }
        for _ in 0..10 {
            let pat: String = gen_word(&mut r, 5, 3)
                .chars()
                .map(|c| if r.range(3) == 0 { '.' } else { c })
                .collect();
            let want = ws.iter().any(|w| wild_match(w, &pat));
            assert_eq!(search_wild(&t.root, pat.as_bytes()), want, "{pat}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. Longest common prefix of a set of words (LeetCode 14). Is a trie the right tool?
// Approach A (best): vertical scan: compare the first word with each other, shrinking the common length. O(total chars), O(1) extra.
// Approach B: sort, then the LCP of the set is the LCP of the first and last word. O(n log n * L). Approach C (trie): insert all words and
// walk from the root while the node has exactly one child and is not a word end. O(total chars) time but O(total chars) memory.
// Say it plainly in the interview: a trie is overkill here; it only wins if the same word set answers MANY prefix queries.
// Rust wrinkle: slice by BYTE index only at a char boundary: compare `as_bytes()` for the length, and since we stop at the first differing
// byte of equal-prefix strings, the cut is always a char boundary for valid UTF-8 (shared bytes before the first difference).
// Interviewer is testing: choosing the simplest correct tool, empty-list and empty-string edge cases.
// Mistakes: panicking on an empty slice (`words[0]`); building a trie because the topic is tries.
// Follow-ups: LCP of every pair (LCP array of a sorted list); longest common SUFFIX (reverse the words); common prefix of file paths by '/' segments.
// ---------------------------------------------------------------------------------------------------------------------
fn common_len(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}
fn lcp_vertical(ws: &[String]) -> String {
    let Some(first) = ws.first() else {
        return String::new();
    };
    let end = ws[1..]
        .iter()
        .fold(first.len(), |end, w| end.min(common_len(first, w)));
    first[..end].to_string()
}
fn lcp_sorted(ws: &[String]) -> String {
    if ws.is_empty() {
        return String::new();
    }
    let mut v = ws.to_vec();
    v.sort();
    let (a, b) = (&v[0], &v[v.len() - 1]);
    a[..common_len(a, b)].to_string()
}
fn lcp_trie(ws: &[String]) -> String {
    let mut t = ArrTrie::default();
    for w in ws {
        t.insert(w);
    }
    let (mut cur, mut out) = (&t.root, String::new());
    loop {
        let mut kids = cur
            .kids
            .iter()
            .enumerate()
            .filter_map(|(i, k)| k.as_deref().map(|k| (i, k)));
        match (kids.next(), kids.next()) {
            (Some((i, k)), None) if !cur.end => {
                out.push((b'a' + i as u8) as char);
                cur = k;
            }
            _ => return out,
        }
    }
}
fn q5() {
    for (ws, want) in [
        (vec!["flower", "flow", "flight"], "fl"),
        (vec!["dog", "racecar", "car"], ""),
        (vec![], ""),
        (vec!["solo"], "solo"),
        (vec!["", "a"], ""),
    ] {
        let ws: Vec<String> = ws.into_iter().map(String::from).collect();
        assert_eq!(lcp_vertical(&ws), want);
        assert_eq!(lcp_sorted(&ws), want);
        assert_eq!(lcp_trie(&ws), want);
    }
    let mut r = Rng(0x5555_AAAA_5555_AAAA);
    for _ in 0..2000 {
        let n = r.range(6);
        let ws: Vec<String> = (0..n).map(|_| gen_word(&mut r, 6, 2)).collect();
        // oracle: the shortest of the pairwise common lengths (n >= 2), or the word itself
        let want = match ws.len() {
            0 => String::new(),
            1 => ws[0].clone(),
            _ => {
                let m = (0..ws.len())
                    .flat_map(|i| (i + 1..ws.len()).map(move |j| (i, j)))
                    .map(|(i, j)| common_len(&ws[i], &ws[j]))
                    .min()
                    .unwrap();
                ws[0][..m].to_string()
            }
        };
        assert_eq!(lcp_vertical(&ws), want);
        assert_eq!(lcp_sorted(&ws), want);
        assert_eq!(lcp_trie(&ws), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q6. Replace Words (LeetCode 648): replace each word of a sentence by the shortest dictionary root that is a prefix of it.
// Approach: trie of roots; for each word walk until a node with `end` (that prefix is the shortest root) or the walk dies (keep the word).
// O(total sentence chars + total root chars). Alternative: HashSet of roots and try every prefix length of every word: O(L^2) per word.
// Rust wrinkle: return a `&str` slice of the input word (no allocation): the borrow lives as long as the sentence. Check `end` BEFORE
// consuming the next byte so the shortest root wins.
// Interviewer is testing: early exit at the first end marker, handling words with no root, linear time claim.
// Mistakes: choosing the longest root (continuing past `end`); allocating a String per prefix; forgetting a root equal to the whole word.
// Follow-ups: longest root instead; replace with the root's id; streaming sentence; roots with uppercase.
// ---------------------------------------------------------------------------------------------------------------------
fn replace_words(roots: &[String], sentence: &str) -> String {
    let mut t = ArrTrie::default();
    for r in roots {
        t.insert(r);
    }
    fn root_of<'a>(t: &ArrTrie, w: &'a str) -> &'a str {
        let mut cur = &t.root;
        for (i, b) in w.bytes().enumerate() {
            if cur.end {
                return &w[..i];
            }
            match cur.kids[ix(b)].as_deref() {
                Some(n) => cur = n,
                None => return w,
            }
        }
        w
    }
    sentence
        .split_whitespace()
        .map(|w| root_of(&t, w))
        .collect::<Vec<_>>()
        .join(" ")
}
fn q6() {
    let roots: Vec<String> = ["cat", "bat", "rat"].map(String::from).to_vec();
    assert_eq!(
        replace_words(&roots, "the cattle was rattled by the battery"),
        "the cat was rat by the bat"
    );
    assert_eq!(replace_words(&[], "a b"), "a b");
    let mut r = Rng(0x6666_6666_0000_1111);
    for _ in 0..2000 {
        let roots: Vec<String> = (0..1 + r.range(5))
            .map(|_| gen_word(&mut r, 3, 3))
            .collect();
        let sentence: Vec<String> = (0..1 + r.range(6))
            .map(|_| gen_word(&mut r, 7, 3))
            .collect();
        let want: Vec<&str> = sentence
            .iter()
            .map(|w| {
                roots
                    .iter()
                    .filter(|x| w.starts_with(x.as_str()))
                    .min_by_key(|x| x.len())
                    .map_or(w.as_str(), |x| &w[..x.len()])
            })
            .collect();
        assert_eq!(replace_words(&roots, &sentence.join(" ")), want.join(" "));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. Longest word in dictionary built one character at a time (LeetCode 720). Ties: lexicographically smallest.
// Approach: trie, then DFS that only descends into children that are themselves word ends (every prefix must be a word). Visiting
// children in a..z order and updating only on a STRICTLY longer path makes the first-found word of each length the smallest. O(total chars).
// Alternative: sort the words and keep a HashSet of buildable ones: also O(n log n * L).
// Rust wrinkle: DFS with a shared `Vec<u8>` path (push, recurse, pop) instead of cloning a String per node.
// Interviewer is testing: the "all prefixes must be words" condition (the empty prefix is free) and the tie-break argument.
// Mistakes: updating on `>=` (picks the larger string); descending through non-end nodes; recursing before checking `end`.
// Follow-ups: return ALL longest words; words may be built from the end too; BFS version (last level reached, first in order).
// ---------------------------------------------------------------------------------------------------------------------
fn longest_buildable(words: &[String]) -> String {
    let mut t = ArrTrie::default();
    for w in words {
        t.insert(w);
    }
    fn dfs(n: &ANode, path: &mut Vec<u8>, best: &mut Vec<u8>) {
        if path.len() > best.len() {
            *best = path.clone();
        }
        for (i, k) in n.kids.iter().enumerate() {
            if let Some(k) = k.as_deref().filter(|k| k.end) {
                path.push(b'a' + i as u8);
                dfs(k, path, best);
                path.pop();
            }
        }
    }
    let mut best = Vec::new();
    dfs(&t.root, &mut Vec::new(), &mut best);
    String::from_utf8(best).unwrap()
}
fn q7() {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        longest_buildable(&v(&["w", "wo", "wor", "worl", "world"])),
        "world"
    );
    assert_eq!(
        longest_buildable(&v(&["a", "banana", "app", "appl", "ap", "apply", "apple"])),
        "apple"
    );
    assert_eq!(longest_buildable(&v(&["b", "ba", "a", "ab"])), "ab"); // tie between "ab" and "ba"
    assert_eq!(longest_buildable(&v(&["xyz"])), "");
    let mut r = Rng(0x7777_1234_8888_4321);
    for _ in 0..2000 {
        let ws: Vec<String> = (0..2 + r.range(14))
            .map(|_| gen_word(&mut r, 4, 2))
            .collect();
        let set: HashSet<&str> = ws.iter().map(|s| s.as_str()).collect();
        let mut best = String::new();
        for w in &ws {
            let ok = (1..=w.len()).all(|k| set.contains(&w[..k]));
            if ok && (w.len() > best.len() || (w.len() == best.len() && *w < best)) {
                best = w.clone();
            }
        }
        assert_eq!(longest_buildable(&ws), best, "{ws:?}");
    }
}

fn main() {
    q4();
    println!("Q4: ok");
    q5();
    println!("Q5: ok");
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(ws: &[&str]) -> Vec<String> {
        ws.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn dot_matches_exactly_one_letter() {
        assert!(wild_match("bad", "b.d") && wild_match("bad", "..."));
        assert!(!wild_match("bad", "ba") && !wild_match("bad", "...."));
    }

    #[test]
    fn roots_and_common_prefixes() {
        let roots = words(&["cat", "bat", "rat"]);
        assert_eq!(
            replace_words(&roots, "the cattle was rattled by the battery"),
            "the cat was rat by the bat"
        );
        let ws = words(&["flower", "flow", "flight"]);
        assert_eq!(
            (lcp_trie(&ws), lcp_sorted(&ws)),
            ("fl".to_string(), "fl".to_string())
        );
    }
}
