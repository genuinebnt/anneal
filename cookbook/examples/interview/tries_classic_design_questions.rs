//! RECIPE 4752 (interview): trie interview questions in Rust: Concatenated Words, then two design questions: a search autocomplete system and an in-memory file system.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 472, 642, 588) and system-design follow-ups: autocomplete state machines, path trees.   Run: cargo run --release --example tries_classic_design_questions
//! COMMON USES: word-break over a trie, typed-character state machines, path tries for file systems and routers.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 4 of 6 of the advanced trie questions. Before: tries_bulk_pattern_matching.rs (Q6-Q8). Next: tries_combining_words.rs (Q12-Q14).
//!
//! QUESTION BANK
//! Q9. Concatenated Words: which words are built from at least two other words in the list (LeetCode 472). [Hard] [asked: common]
//! Q10. Design Search Autocomplete System with an input(c) state machine and an end marker '#' (LeetCode 642). [Hard] [asked: very common]
//! Q11. Design an in-memory file system with mkdir, ls, addContentToFile, readContentFromFile (LeetCode 588, a path trie). [Hard] [asked: very common]

use std::collections::{BTreeMap, BTreeSet, HashSet};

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
// Q9. Concatenated Words (LeetCode 472): from a list of distinct words, return those that are a concatenation of at least two OTHER words
// from the list.
// Approach: put all words in a trie. For each word run the Word Break DP, walking the trie from every reachable boundary; forbid the single
// piece that covers the whole word (start 0, end at the last letter), so reaching the end requires >= 2 pieces. O(total chars * L) overall.
// Alternative: sort by length and DP each word against a HashSet of the shorter words (substring hashing: O(L^2) per word).
// Rust wrinkle: reuse the same arena trie for every word (build once). Shorter words only can be pieces, but because the whole word is the only
// piece of full length and is excluded, no explicit length ordering is needed.
// Interviewer is testing: reducing to Word Break, the "at least two" subtlety, reuse of one trie for all words, and complexity vs the hash version.
// Mistakes: counting a word as built from itself; including the empty string; recursion without memo (exponential).
// Follow-ups: longest concatenated word; count the number of ways; allow each word to be used once only (bitmask/backtracking).
// ---------------------------------------------------------------------------------------------------------------------
fn concatenated_words(words: &[String]) -> Vec<String> {
    let (mut go, mut end) = (vec![[0u32; 26]], vec![false]);
    for w in words.iter().filter(|w| !w.is_empty()) {
        let mut cur = 0usize;
        for b in w.bytes() {
            if go[cur][ix(b)] == 0 {
                go.push([0; 26]);
                end.push(false);
                let id = (go.len() - 1) as u32;
                go[cur][ix(b)] = id;
            }
            cur = go[cur][ix(b)] as usize;
        }
        end[cur] = true;
    }
    let mut res = Vec::new();
    for w in words.iter().filter(|w| !w.is_empty()) {
        let b = w.as_bytes();
        let mut dp = vec![false; b.len() + 1];
        dp[0] = true;
        for i in 0..b.len() {
            if !dp[i] {
                continue;
            }
            let mut cur = 0usize;
            for j in i..b.len() {
                match go[cur][ix(b[j])] {
                    0 => break,
                    n => cur = n as usize,
                }
                if end[cur] && !(i == 0 && j + 1 == b.len()) {
                    dp[j + 1] = true;
                }
            }
        }
        if dp[b.len()] {
            res.push(w.clone());
        }
    }
    res.sort();
    res
}
fn q9() {
    let d = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        concatenated_words(&d(&[
            "cat",
            "cats",
            "catsdogcats",
            "dog",
            "dogcatsdog",
            "hippopotamuses",
            "rat",
            "ratcatdogcat"
        ])),
        vec!["catsdogcats", "dogcatsdog", "ratcatdogcat"]
    );
    assert_eq!(
        concatenated_words(&d(&["cat", "dog", "catdog"])),
        vec!["catdog"]
    );
    assert!(concatenated_words(&d(&["a"])).is_empty());
    fn brute(s: &str, set: &HashSet<&str>) -> bool {
        s.is_empty() || (1..=s.len()).any(|k| set.contains(&s[..k]) && brute(&s[k..], set))
    }
    let mut r = Rng(0x9999_4747_0000_2222);
    for _ in 0..2000 {
        let set: BTreeSet<String> = (0..1 + r.range(8))
            .map(|_| gen_word(&mut r, 6, 2))
            .collect();
        let words: Vec<String> = set.iter().cloned().collect();
        let want: Vec<String> = words
            .iter()
            .filter(|w| {
                let others: HashSet<&str> =
                    set.iter().filter(|x| x != w).map(|x| x.as_str()).collect();
                brute(w, &others) // distinct words: a split into others needs at least two pieces
            })
            .cloned()
            .collect();
        assert_eq!(concatenated_words(&words), want, "{words:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Design Search Autocomplete System (LeetCode 642): `input(c)` is called per typed character; for a normal char return the top 3
// historical sentences (by hot degree = times typed, ties alphabetical) that start with everything typed so far; '#' ends the sentence:
// record it (count + 1), reset, return [].
// Approach: a trie plus a CURSOR: the state machine remembers the node for the current prefix, so each character costs O(1) to advance (not a
// walk from the root). Once the cursor falls off the trie it stays dead (None) until '#', but the typed text still accumulates so '#' records it.
// Ranking at query time: collect the subtree under the cursor and take the best 3 (or keep a per-node top-3 cache, Q10 of the core file).
// Rust wrinkle: the cursor cannot be a `&Node` stored next to `&mut self` (self-referential borrow), so nodes live in an arena and the cursor is
// an `Option<usize>`. Children are `BTreeMap<char, usize>` because sentences contain spaces and any char, and sorted order helps ties.
// Interviewer is testing: modelling an object with mutable session state, the arena/cursor pattern, the '#' reset, and tie-breaking.
// Mistakes: restarting from the root each call (O(n^2) per sentence); forgetting to reset the cursor and buffer on '#'; recording nothing when the
// cursor died; returning more than 3.
// Follow-ups: per-node top-3 caches; decay of old counts; backspace support (keep a stack of cursors); sharded tries by first letter.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct SNode {
    kids: BTreeMap<char, usize>,
    count: u32,
}
struct AutoSystem {
    nodes: Vec<SNode>,
    cursor: Option<usize>,
    typed: String,
}
fn hot_cmp(a: &(u32, String), b: &(u32, String)) -> std::cmp::Ordering {
    b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1))
}
impl AutoSystem {
    fn new(sentences: &[(String, u32)]) -> Self {
        let mut s = AutoSystem {
            nodes: vec![SNode::default()],
            cursor: Some(0),
            typed: String::new(),
        };
        for (w, c) in sentences {
            s.record(w, *c);
        }
        s
    }
    fn record(&mut self, w: &str, add: u32) {
        let mut cur = 0usize;
        for c in w.chars() {
            cur = match self.nodes[cur].kids.get(&c) {
                Some(&n) => n,
                None => {
                    self.nodes.push(SNode::default());
                    let id = self.nodes.len() - 1;
                    self.nodes[cur].kids.insert(c, id);
                    id
                }
            };
        }
        self.nodes[cur].count += add;
    }
    fn input(&mut self, c: char) -> Vec<String> {
        if c == '#' {
            let typed = std::mem::take(&mut self.typed);
            self.record(&typed, 1);
            self.cursor = Some(0);
            return Vec::new();
        }
        self.typed.push(c);
        self.cursor = self
            .cursor
            .and_then(|u| self.nodes[u].kids.get(&c).copied()); // O(log k): one edge, not a walk from the root
        let Some(start) = self.cursor else {
            return Vec::new();
        };
        let mut all = Vec::new();
        let mut stack = vec![(start, self.typed.clone())];
        while let Some((u, s)) = stack.pop() {
            if self.nodes[u].count > 0 {
                all.push((self.nodes[u].count, s.clone()));
            }
            for (&ch, &v) in &self.nodes[u].kids {
                let mut t = s.clone();
                t.push(ch);
                stack.push((v, t));
            }
        }
        all.sort_by(hot_cmp);
        all.into_iter().take(3).map(|x| x.1).collect()
    }
}
fn q10() {
    let mut a = AutoSystem::new(&[
        ("i love you".into(), 5),
        ("island".into(), 3),
        ("ironman".into(), 2),
        ("i love leetcode".into(), 2),
    ]);
    assert_eq!(
        a.input('i'),
        vec!["i love you", "island", "i love leetcode"]
    );
    assert_eq!(a.input(' '), vec!["i love you", "i love leetcode"]);
    assert!(a.input('a').is_empty());
    assert!(a.input('#').is_empty());
    assert_eq!(
        a.input('i'),
        vec!["i love you", "island", "i love leetcode"]
    );
    assert_eq!(a.input(' '), vec!["i love you", "i love leetcode", "i a"]);
    let mut r = Rng(0xAA10_0000_0000_0A10);
    let alpha = ['a', 'b', ' '];
    for _ in 0..500 {
        let init: BTreeMap<String, u32> = (0..r.range(6))
            .map(|_| {
                (
                    (0..1 + r.range(4))
                        .map(|_| alpha[r.range(3)])
                        .collect::<String>(),
                    1 + r.range(3) as u32,
                )
            })
            .collect();
        let mut sys = AutoSystem::new(
            &init
                .iter()
                .map(|(s, &c)| (s.clone(), c))
                .collect::<Vec<_>>(),
        );
        let (mut model, mut typed) = (init, String::new());
        for _ in 0..60 {
            let c = if r.range(6) == 0 {
                '#'
            } else {
                alpha[r.range(3)]
            };
            let got = sys.input(c);
            if c == '#' {
                *model.entry(std::mem::take(&mut typed)).or_insert(0) += 1;
                assert!(got.is_empty());
            } else {
                typed.push(c);
                let mut all: Vec<(u32, String)> = model
                    .iter()
                    .filter(|(s, _)| s.starts_with(typed.as_str()))
                    .map(|(s, &c)| (c, s.clone()))
                    .collect();
                all.sort_by(hot_cmp);
                assert_eq!(
                    got,
                    all.into_iter().take(3).map(|x| x.1).collect::<Vec<_>>(),
                    "typed {typed:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Design an in-memory file system (LeetCode 588): ls(path), mkdir(path), addContentToFile(path, text), readContentFromFile(path).
// Approach: a PATH TRIE: each node is a directory or file; children keyed by path SEGMENT (a `String`, not a char). `ls` of a directory lists
// child names sorted (a `BTreeMap` gives that for free); `ls` of a file returns just its name. mkdir creates every missing segment;
// addContentToFile creates the file if needed and appends. All ops O(path length) (plus O(k log k) for ls without BTreeMap).
// Rust wrinkle: walking down while CREATING needs `cur = cur.kids.entry(seg.to_string()).or_default();`: a `&mut` cursor reassigned each step.
// Returning `&mut FsNode` from a helper (`walk_create`) keeps mkdir and add one-liners. Content `Option<String>` doubles as the "is a file" flag.
// Interviewer is testing: the trie generalization (segments instead of chars), sorted listing, the file-vs-directory distinction for `ls`.
// Mistakes: splitting "/" into empty segments (filter them out); overwriting file content instead of appending; unsorted ls output.
// Follow-ups: delete / move (reattach a subtree with `remove` + `insert`); rename; sizes and `du`; permissions; persistence (arena + serialization).
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct FsNode {
    kids: BTreeMap<String, FsNode>,
    content: Option<String>,
}
#[derive(Default)]
struct Fs {
    root: FsNode,
}
fn parts(p: &str) -> impl Iterator<Item = &str> {
    p.split('/').filter(|s| !s.is_empty())
}
impl Fs {
    fn walk_create(&mut self, path: &str) -> &mut FsNode {
        let mut cur = &mut self.root;
        for seg in parts(path) {
            cur = cur.kids.entry(seg.to_string()).or_default();
        }
        cur
    }
    fn walk(&self, path: &str) -> Option<&FsNode> {
        let mut cur = &self.root;
        for seg in parts(path) {
            cur = cur.kids.get(seg)?;
        }
        Some(cur)
    }
    fn mkdir(&mut self, path: &str) {
        self.walk_create(path);
    }
    fn add_content(&mut self, path: &str, text: &str) {
        self.walk_create(path)
            .content
            .get_or_insert_with(String::new)
            .push_str(text);
    }
    fn read(&self, path: &str) -> Option<&str> {
        self.walk(path)?.content.as_deref()
    }
    fn ls(&self, path: &str) -> Vec<String> {
        match self.walk(path) {
            None => vec![],
            Some(n) if n.content.is_some() => vec![parts(path).last().unwrap().to_string()],
            Some(n) => n.kids.keys().cloned().collect(),
        }
    }
}
fn q11() {
    let mut fs = Fs::default();
    assert!(fs.ls("/").is_empty());
    fs.mkdir("/a/b/c");
    fs.add_content("/a/b/c/d", "hel");
    fs.add_content("/a/b/c/d", "lo");
    assert_eq!(fs.ls("/"), vec!["a"]);
    assert_eq!(fs.read("/a/b/c/d"), Some("hello"));
    assert_eq!(fs.ls("/a/b/c/d"), vec!["d"]);
    assert_eq!(fs.ls("/a/b/c"), vec!["d"]);
    assert_eq!(fs.read("/a/b/c"), None);
    // oracle: a flat model of directories (a set of paths) and files (a map path -> content)
    let mut r = Rng(0xF5F5_0000_1111_F5F5);
    for _ in 0..2000 {
        let (mut fs, mut dirs, mut files) = (
            Fs::default(),
            BTreeSet::<String>::new(),
            BTreeMap::<String, String>::new(),
        );
        let dn = ["a", "b", "c"];
        let fnm = ["f", "g"];
        for _ in 0..25 {
            let depth = r.range(3);
            let dir_path: Vec<&str> = (0..depth).map(|_| dn[r.range(3)]).collect();
            let mut add_dirs = |p: &[&str]| {
                for k in 1..=p.len() {
                    dirs.insert(format!("/{}", p[..k].join("/")));
                }
            };
            match r.range(3) {
                0 => {
                    fs.mkdir(&format!("/{}", dir_path.join("/")));
                    add_dirs(&dir_path);
                }
                1 => {
                    let f = fnm[r.range(2)];
                    let path = format!(
                        "/{}",
                        dir_path
                            .iter()
                            .chain(std::iter::once(&f))
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("/")
                    );
                    let text = ["x", "yz"][r.range(2)];
                    fs.add_content(&path, text);
                    add_dirs(&dir_path);
                    files.entry(path).or_default().push_str(text);
                }
                _ => {
                    let path = format!("/{}", dir_path.join("/"));
                    let want: Vec<String> = {
                        let prefix = if path == "/" {
                            "/".to_string()
                        } else {
                            format!("{path}/")
                        };
                        let mut names: BTreeSet<String> = BTreeSet::new();
                        for p in dirs.iter().chain(files.keys()) {
                            if let Some(rest) = p.strip_prefix(prefix.as_str()) {
                                names.insert(rest.split('/').next().unwrap().to_string());
                            }
                        }
                        names.into_iter().collect()
                    };
                    assert_eq!(fs.ls(&path), want, "ls {path}");
                }
            }
        }
        for (p, c) in &files {
            assert_eq!(fs.read(p), Some(c.as_str()));
            assert_eq!(fs.ls(p), vec![p.rsplit('/').next().unwrap().to_string()]);
        }
    }
}

fn main() {
    q9();
    println!("Q9: ok");
    q10();
    println!("Q10: ok");
    q11();
    println!("Q11: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_system_lists_dirs_sorted_and_a_file_as_itself() {
        let mut fs = Fs::default();
        fs.mkdir("/a/b/c");
        fs.add_content("/a/b/c/d", "hello");
        fs.add_content("/a/b/c/d", " world");
        assert_eq!(fs.read("/a/b/c/d"), Some("hello world"));
        assert_eq!(fs.ls("/"), ["a"]);
        assert_eq!(fs.ls("/a/b/c/d"), ["d"]);
    }

    #[test]
    fn concatenated_words_example() {
        let ws: Vec<String> = [
            "cat",
            "cats",
            "catsdogcats",
            "dog",
            "dogcatsdog",
            "rat",
            "ratcatdogcat",
        ]
        .iter()
        .map(|w| w.to_string())
        .collect();
        let mut got = concatenated_words(&ws);
        got.sort();
        assert_eq!(got, ["catsdogcats", "dogcatsdog", "ratcatdogcat"]);
    }
}
