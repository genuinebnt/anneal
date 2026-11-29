//! RECIPE 631 (interview): advanced trie interview questions in Rust: Word Search II, a trie walked by a grid DFS that prunes finished branches.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 212) and word games: many words searched at once in a letter grid.   Run: cargo run --release --example tries_advanced_questions
//! COMMON USES: boggle and crossword solvers, searching many patterns at once, pruning a search with a shared prefix structure.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 1 of 6 of the advanced trie questions. Next: tries_binary_xor_questions.rs (Q2-Q5).
//!
//! QUESTION BANK
//! Q1. Word Search II: find all dictionary words in a letter grid (adjacent cells, no cell reused). Trie + DFS + pruning exhausted branches (LeetCode 212). [Hard] [asked: very common]

use std::collections::BTreeSet;
use std::time::Instant;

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
// Q1. Word Search II (LeetCode 212): given a grid of letters and a word list, return every word that can be traced through
// horizontally/vertically adjacent cells without reusing a cell.
// Approach (naive): run a Word Search I DFS for every word from every cell: O(W * cells * 3^L). Approach (trie): insert all words once, then
// DFS from each cell WALKING THE TRIE: one DFS serves every word that shares the path, and a branch dies as soon as no word continues it.
// The key optimization interviewers wait for is PRUNING: when a node has no word and no children left, delete it from its parent so later
// DFS calls stop at the parent. Time O(cells * 3^L) worst case but far less in practice; space O(total word chars).
// Rust wrinkle: the DFS holds `&mut` to the current trie node and to the board. Take the child with `node.kids[i].as_mut()` (a `let ... else`
// return when missing), `take()` the stored word so it is reported once (no HashSet needed), mark the cell visited by overwriting it with '#'
// and RESTORE it after (no separate visited array), and prune with `node.kids[i] = None` AFTER the last use of `child`: NLL ends the borrow there.
// Interviewer is testing: whether you move from per-word DFS to a trie, restore state on backtrack, dedupe results, and prune.
// Mistakes: forgetting to restore the cell; reporting a word twice (found via two paths); not pruning (TLE on dense boards); allocating a new
// String at every step instead of storing the word at its end node.
// Follow-ups: diagonal moves; return the paths; boards with 10^4 words (iterative DFS to avoid deep recursion); Boggle scoring.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct WNode {
    kids: [Option<Box<WNode>>; 26],
    word: Option<String>,
}
impl WNode {
    fn is_leaf(&self) -> bool {
        self.word.is_none() && self.kids.iter().all(|k| k.is_none())
    }
}
const DIRS: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
fn neighbours(b: &[Vec<u8>], r: usize, c: usize) -> impl Iterator<Item = (usize, usize)> {
    let (h, w) = (b.len() as i32, b[0].len() as i32);
    DIRS.iter()
        .map(move |&(dr, dc)| (r as i32 + dr, c as i32 + dc))
        .filter(move |&(nr, nc)| nr >= 0 && nc >= 0 && nr < h && nc < w)
        .map(|(nr, nc)| (nr as usize, nc as usize))
}
fn find_words(board: &[Vec<u8>], words: &[String], calls: &mut u64) -> Vec<String> {
    let mut root = WNode::default();
    for w in words {
        let mut cur = &mut root;
        for b in w.bytes() {
            cur = cur.kids[ix(b)].get_or_insert_with(Default::default);
        }
        cur.word = Some(w.clone());
    }
    fn dfs(
        b: &mut Vec<Vec<u8>>,
        r: usize,
        c: usize,
        node: &mut WNode,
        out: &mut Vec<String>,
        calls: &mut u64,
    ) {
        *calls += 1;
        let ch = b[r][c];
        if ch == b'#' {
            return;
        }
        let i = ix(ch);
        let Some(child) = node.kids[i].as_mut() else {
            return;
        };
        if let Some(w) = child.word.take() {
            out.push(w); // take(): this word can never be reported again
        }
        b[r][c] = b'#';
        let ns: Vec<_> = neighbours(b, r, c).collect();
        for (nr, nc) in ns {
            dfs(b, nr, nc, child, out, calls);
        }
        b[r][c] = ch;
        if child.is_leaf() {
            node.kids[i] = None; // prune the exhausted branch
        }
    }
    let (mut out, mut b) = (Vec::new(), board.to_vec());
    if !b.is_empty() {
        for r in 0..b.len() {
            for c in 0..b[0].len() {
                dfs(&mut b, r, c, &mut root, &mut out, calls);
            }
        }
    }
    out.sort();
    out
}
fn find_words_naive(board: &[Vec<u8>], words: &[String], calls: &mut u64) -> Vec<String> {
    fn exists(b: &mut Vec<Vec<u8>>, r: usize, c: usize, w: &[u8], calls: &mut u64) -> bool {
        *calls += 1;
        if b[r][c] != w[0] {
            return false;
        }
        if w.len() == 1 {
            return true;
        }
        let ch = b[r][c];
        b[r][c] = b'#';
        let ns: Vec<_> = neighbours(b, r, c).collect();
        let found = ns
            .into_iter()
            .any(|(nr, nc)| exists(b, nr, nc, &w[1..], calls));
        b[r][c] = ch;
        found
    }
    let mut b = board.to_vec();
    let mut out: Vec<String> = Vec::new();
    if !b.is_empty() {
        for w in words {
            if (0..b.len())
                .any(|r| (0..b[0].len()).any(|c| exists(&mut b, r, c, w.as_bytes(), calls)))
            {
                out.push(w.clone());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}
fn rand_board(r: &mut Rng, h: usize, w: usize, alpha: usize) -> Vec<Vec<u8>> {
    (0..h)
        .map(|_| (0..w).map(|_| b'a' + r.range(alpha) as u8).collect())
        .collect()
}
fn q1() {
    let board: Vec<Vec<u8>> = ["oaan", "etae", "ihkr", "iflv"]
        .iter()
        .map(|s| s.bytes().collect())
        .collect();
    let words: Vec<String> = ["oath", "pea", "eat", "rain"].map(String::from).to_vec();
    let mut calls = 0;
    assert_eq!(find_words(&board, &words, &mut calls), vec!["eat", "oath"]);
    assert!(find_words(&[], &words, &mut calls).is_empty());
    let mut r = Rng(0x2121_2121_ABCD_0001);
    for _ in 0..2000 {
        let (h, w) = (1 + r.range(4), 1 + r.range(4));
        let board = rand_board(&mut r, h, w, 3);
        let set: BTreeSet<String> = (0..1 + r.range(10))
            .map(|_| gen_word(&mut r, 6, 3))
            .collect();
        let words: Vec<String> = set.into_iter().collect();
        let (mut c1, mut c2) = (0, 0);
        assert_eq!(
            find_words(&board, &words, &mut c1),
            find_words_naive(&board, &words, &mut c2),
            "{board:?} {words:?}"
        );
    }
    // speed: 12x12 board over 4 letters, 400 words
    let big = rand_board(&mut r, 12, 12, 4);
    let set: BTreeSet<String> = (0..400)
        .map(|_| {
            let n = 4 + r.range(5);
            (0..n)
                .map(|_| (b'a' + r.range(4) as u8) as char)
                .collect::<String>()
        })
        .collect();
    let words: Vec<String> = set.into_iter().collect();
    let (mut c_trie, mut c_naive) = (0u64, 0u64);
    let t0 = Instant::now();
    let a = find_words(&big, &words, &mut c_trie);
    let t_trie = t0.elapsed();
    let t0 = Instant::now();
    let b = find_words_naive(&big, &words, &mut c_naive);
    let t_naive = t0.elapsed();
    assert_eq!(a, b);
    println!(
        "    Q1: {} words found; DFS calls trie {c_trie} vs per-word {c_naive} ({:.1}x fewer); time {t_trie:?} vs {t_naive:?}",
        a.len(),
        c_naive as f64 / c_trie as f64
    );
    assert!(c_trie < c_naive);
}

fn main() {
    q1();
    println!("Q1: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_words_of_the_leetcode_example() {
        let board: Vec<Vec<u8>> = ["oaan", "etae", "ihkr", "iflv"]
            .iter()
            .map(|r| r.bytes().collect())
            .collect();
        let words: Vec<String> = ["oath", "pea", "eat", "rain"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        let (mut a, mut b) = (0, 0);
        let mut found = find_words(&board, &words, &mut a);
        found.sort();
        assert_eq!(found, ["eat", "oath"]);
        let mut naive = find_words_naive(&board, &words, &mut b);
        naive.sort();
        assert_eq!(naive, found);
    }
}
