//! RECIPE 4753 (interview): trie interview questions in Rust about putting words together: Palindrome Pairs, shortest unique prefixes, Word Squares.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 336, 425) and word games; unique prefixes for short command and identifier abbreviations.   Run: cargo run --release --example tries_combining_words
//! COMMON USES: tries of reversed words, pass counts per node, backtracking with prefix lookups.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 5 of 6 of the advanced trie questions. Before: tries_classic_design_questions.rs (Q9-Q11). Next: tries_consistent_with_a_cache.rs (Q15).
//!
//! QUESTION BANK
//! Q12. Palindrome Pairs: all pairs of words whose concatenation is a palindrome (trie of reversed words, LeetCode 336). [Hard] [asked: common]
//! Q13. Shortest unique prefix for each word (pass counts in the trie). [Medium] [asked: common]
//! Q14. Word Squares: all squares where the k-th row equals the k-th column (backtracking with prefix lookups, LeetCode 425). [Hard] [asked: occasional]

use std::collections::BTreeSet;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift, random words, letter index.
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
fn gen_word(r: &mut Rng, max_len: usize, alpha: usize) -> String {
    let n = 1 + r.range(max_len);
    (0..n)
        .map(|_| (b'a' + r.range(alpha) as u8) as char)
        .collect()
}
fn ix(b: u8) -> usize {
    (b - b'a') as usize
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. Palindrome Pairs (LeetCode 336): given distinct words, return all (i, j), i != j, with words[i] + words[j] a palindrome.
// Approach A (brute): all pairs and a palindrome check: O(n^2 * L). Approach B (hash map): for each word try every split (prefix, suffix);
// if prefix is a palindrome look up reverse(suffix), and vice versa. O(n * L^2). Approach C (trie of REVERSED words), below, same bound with
// prefix sharing: insert each word reversed; at every node on its path record the word's id in `pal` when the REMAINING reversed part is a
// palindrome. Then walk each word forward through the trie: (1) whenever the walk passes a node where some word j ENDS and the leftover tail
// of our word is a palindrome, (i, j) is a pair (j shorter or equal); (2) if the whole word is consumed, every id in that node's `pal` list is a
// pair (j longer). The empty word pairs with every palindrome and needs no special case.
// Rust wrinkle: arena nodes with `pal: Vec<usize>`; compute palindromicity with `b.iter().eq(b.iter().rev())` on byte slices (no allocation).
// `nodes.push` while holding an index (not a reference) keeps the borrow checker quiet.
// Interviewer is testing: the case analysis by length (shorter / equal / longer), the empty string, not pairing a word with itself.
// Mistakes: counting the equal-length case twice; forgetting the empty word; pairing i with i for palindromic words; O(n^2) brute force.
// Follow-ups: ordered output; words with duplicates (then dedupe pairs); k-palindromes; longest palindromic concatenation.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct PNode {
    kids: [u32; 26],
    word: Option<usize>,
    pal: Vec<usize>,
}
fn is_pal(b: &[u8]) -> bool {
    b.iter().eq(b.iter().rev())
}
fn palindrome_pairs(words: &[String]) -> Vec<(usize, usize)> {
    let mut nodes = vec![PNode::default()];
    for (j, w) in words.iter().enumerate() {
        let rev: Vec<u8> = w.bytes().rev().collect();
        let mut cur = 0usize;
        for t in 0..=rev.len() {
            if is_pal(&rev[t..]) {
                nodes[cur].pal.push(j);
            }
            if t == rev.len() {
                break;
            }
            let c = ix(rev[t]);
            if nodes[cur].kids[c] == 0 {
                nodes.push(PNode::default());
                let id = (nodes.len() - 1) as u32;
                nodes[cur].kids[c] = id;
            }
            cur = nodes[cur].kids[c] as usize;
        }
        nodes[cur].word = Some(j);
    }
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let b = w.as_bytes();
        let mut cur = 0usize;
        let mut alive = true;
        for t in 0..b.len() {
            if let Some(j) = nodes[cur].word
                && j != i
                && is_pal(&b[t..])
            {
                out.push((i, j)); // word j (shorter) ends here and what remains of ours is a palindrome
            }
            match nodes[cur].kids[ix(b[t])] {
                0 => {
                    alive = false;
                    break;
                }
                n => cur = n as usize,
            }
        }
        if alive {
            out.extend(nodes[cur].pal.iter().filter(|&&j| j != i).map(|&j| (i, j))); // our word fully consumed: j equal or longer
        }
    }
    out.sort();
    out
}
fn q12() {
    let d = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        palindrome_pairs(&d(&["abcd", "dcba", "lls", "s", "sssll"])),
        vec![(0, 1), (1, 0), (2, 4), (3, 2)]
    );
    assert_eq!(
        palindrome_pairs(&d(&["bat", "tab", "cat"])),
        vec![(0, 1), (1, 0)]
    );
    assert_eq!(palindrome_pairs(&d(&["a", ""])), vec![(0, 1), (1, 0)]);
    let mut r = Rng(0x1212_AAAA_3434_BBBB);
    for _ in 0..2000 {
        let mut set: BTreeSet<String> = (0..1 + r.range(9))
            .map(|_| gen_word(&mut r, 4, 2))
            .collect();
        if r.range(4) == 0 {
            set.insert(String::new());
        }
        let mut words: Vec<String> = set.into_iter().collect();
        words.reverse();
        let mut want = Vec::new();
        for i in 0..words.len() {
            for j in 0..words.len() {
                if i != j && is_pal(format!("{}{}", words[i], words[j]).as_bytes()) {
                    want.push((i, j));
                }
            }
        }
        assert_eq!(palindrome_pairs(&words), want, "{words:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. Shortest unique prefix for each word (e.g. {"zebra","dog","duck","dove"} -> {"z","dog","du","dov"}).
// Approach: insert all words with a PASS COUNT per node (how many words go through it). For each word, walk down and stop at the first node
// whose count is 1: nobody else shares that prefix. O(total chars). Brute force: for each word try each prefix length against all other
// words: O(n^2 * L). If a word is a prefix of another (e.g. "a" and "ab"), no proper unique prefix exists: report the whole word.
// Rust wrinkle: counts live in the nodes, so one pass over the input builds them and the query pass only reads: build `&mut`, then freeze.
// Interviewer is testing: aggregate-in-node (counts), the prefix-of-another-word edge case, and whether you can state why count == 1 suffices.
// Mistakes: stopping when `end` is set instead of when count is 1; off-by-one in the returned slice; quadratic comparison of all pairs.
// Follow-ups: shortest prefix that is unique AND at least 3 chars (clamp); abbreviations (LeetCode 527); handling duplicates in the input.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct PassNode {
    kids: [Option<Box<PassNode>>; 26],
    pass: usize,
}
fn shortest_unique_prefixes(words: &[String]) -> Vec<String> {
    let mut root = PassNode::default();
    for w in words {
        let mut cur = &mut root;
        for b in w.bytes() {
            cur = cur.kids[ix(b)].get_or_insert_with(Default::default);
            cur.pass += 1;
        }
    }
    words
        .iter()
        .map(|w| {
            let mut cur = &root;
            for (i, b) in w.bytes().enumerate() {
                cur = cur.kids[ix(b)].as_deref().unwrap();
                if cur.pass == 1 {
                    return w[..=i].to_string();
                }
            }
            w.clone() // another word extends this one: no shorter unique prefix
        })
        .collect()
}
fn q13() {
    let d = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        shortest_unique_prefixes(&d(&["zebra", "dog", "duck", "dove"])),
        d(&["z", "dog", "du", "dov"])
    );
    assert_eq!(shortest_unique_prefixes(&d(&["a", "ab"])), d(&["a", "ab"]));
    assert!(shortest_unique_prefixes(&[]).is_empty());
    let mut r = Rng(0x1313_5A5A_0000_1313);
    for _ in 0..2000 {
        let set: BTreeSet<String> = (0..1 + r.range(10))
            .map(|_| gen_word(&mut r, 5, 3))
            .collect();
        let words: Vec<String> = set.into_iter().collect();
        let want: Vec<String> = words
            .iter()
            .map(|w| {
                (1..=w.len())
                    .find(|&k| words.iter().filter(|o| o.starts_with(&w[..k])).count() == 1)
                    .map_or(w.clone(), |k| w[..k].to_string())
            })
            .collect();
        assert_eq!(shortest_unique_prefixes(&words), want, "{words:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. Word Squares (LeetCode 425): given distinct words of equal length n, find all sequences of n words forming a square whose k-th ROW
// reads the same as its k-th COLUMN. A word may be reused.
// Approach: backtracking by rows. After choosing rows 0..k, row k must start with the letters rows[0][k], rows[1][k], ..., rows[k-1][k]: a
// PREFIX. A trie that stores, at every node, the list of word ids sharing that prefix makes "all words with this prefix" an O(prefix) lookup.
// Brute force tries |W|^n combinations. With the trie, branching shrinks quickly because each new row is heavily constrained.
// Rust wrinkle: the trie node holds `Vec<usize>` ids (not Strings): candidates borrow from the arena while the recursion pushes onto a separate
// `rows` Vec: two disjoint things, so no clone is needed except when recording a finished square.
// Interviewer is testing: seeing the prefix constraint (symmetry), pruning early, and the memory trade-off of ids at every node (O(n * L)).
// Mistakes: building the prefix from the wrong index (rows[i][k] vs rows[k][i] are the same thing by symmetry, but be consistent); not
// allowing reuse; forgetting that the prefix for the first row is empty (all words).
// Follow-ups: sorted-array range instead of per-node lists (less memory); count squares only; non-square rectangles.
// ---------------------------------------------------------------------------------------------------------------------
fn word_squares(words: &[String]) -> Vec<Vec<String>> {
    let Some(first) = words.first() else {
        return vec![];
    };
    let n = first.len();
    let mut kids: Vec<[u32; 26]> = vec![[0; 26]];
    let mut ids: Vec<Vec<usize>> = vec![Vec::new()];
    for (i, w) in words.iter().enumerate() {
        let mut cur = 0usize;
        ids[0].push(i);
        for b in w.bytes() {
            if kids[cur][ix(b)] == 0 {
                kids.push([0; 26]);
                ids.push(Vec::new());
                let id = (kids.len() - 1) as u32;
                kids[cur][ix(b)] = id;
            }
            cur = kids[cur][ix(b)] as usize;
            ids[cur].push(i);
        }
    }
    fn go(
        words: &[String],
        kids: &[[u32; 26]],
        ids: &[Vec<usize>],
        n: usize,
        rows: &mut Vec<usize>,
        out: &mut Vec<Vec<String>>,
    ) {
        if rows.len() == n {
            out.push(rows.iter().map(|&i| words[i].clone()).collect());
            return;
        }
        let k = rows.len();
        let mut cur = 0usize;
        for &r in rows.iter() {
            match kids[cur][ix(words[r].as_bytes()[k])] {
                0 => return, // no word has this prefix: prune
                nx => cur = nx as usize,
            }
        }
        for &cand in &ids[cur] {
            rows.push(cand);
            go(words, kids, ids, n, rows, out);
            rows.pop();
        }
    }
    let mut out = Vec::new();
    go(words, &kids, &ids, n, &mut Vec::new(), &mut out);
    out.sort();
    out
}
fn q14() {
    let d = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        word_squares(&d(&["area", "lead", "wall", "lady", "ball"])),
        vec![
            d(&["ball", "area", "lead", "lady"]),
            d(&["wall", "area", "lead", "lady"])
        ]
    );
    assert!(word_squares(&[]).is_empty());
    let mut r = Rng(0x1414_0000_FEED_1414);
    for _ in 0..2000 {
        let n = 1 + r.range(3);
        let set: BTreeSet<String> = (0..1 + r.range(6))
            .map(|_| {
                (0..n)
                    .map(|_| (b'a' + r.range(2) as u8) as char)
                    .collect::<String>()
            })
            .collect();
        let words: Vec<String> = set.into_iter().collect();
        // brute force: every n-tuple of words, check row k == column k
        let mut want = Vec::new();
        let mut idx = vec![0usize; n];
        loop {
            let rows: Vec<&String> = idx.iter().map(|&i| &words[i]).collect();
            if (0..n).all(|i| (0..n).all(|j| rows[i].as_bytes()[j] == rows[j].as_bytes()[i])) {
                want.push(rows.into_iter().cloned().collect::<Vec<_>>());
            }
            let mut p = n;
            while p > 0 && idx[p - 1] + 1 == words.len() {
                idx[p - 1] = 0;
                p -= 1;
            }
            if p == 0 {
                break;
            }
            idx[p - 1] += 1;
        }
        want.sort();
        assert_eq!(word_squares(&words), want, "{words:?}");
    }
}

fn main() {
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
    fn examples_from_the_questions() {
        let mut pairs = palindrome_pairs(&words(&["abcd", "dcba", "lls", "s", "sssll"]));
        pairs.sort();
        assert_eq!(pairs, [(0, 1), (1, 0), (2, 4), (3, 2)]);
        let p = shortest_unique_prefixes(&words(&["zebra", "dog", "duck", "dove"]));
        assert_eq!(p, ["z", "dog", "du", "dov"]);
    }
}
