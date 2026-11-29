//! RECIPE 4751 (interview): trie interview questions in Rust about many patterns at once: Stream of Characters, Aho-Corasick, and prefix-plus-suffix word search.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 1032, 745) and multi-pattern scanning: keyword filters, log scanners, intrusion detection.   Run: cargo run --release --example tries_bulk_pattern_matching
//! COMMON USES: reversed-word tries for suffix queries, failure links (Aho-Corasick), combined prefix and suffix keys.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 3 of 6 of the advanced trie questions. Before: tries_binary_xor_questions.rs (Q2-Q5). Next: tries_classic_design_questions.rs (Q9-Q11).
//!
//! QUESTION BANK
//! Q6. Stream of Characters: after each letter, does some word end the stream? Reversed-word trie (LeetCode 1032). [Hard] [asked: common]
//! Q7. Aho-Corasick: find every occurrence of many patterns in a text in one pass (failure links). [Hard] [asked: common]
//! Q8. Prefix and Suffix Search: the largest index of a word with a given prefix and suffix (LeetCode 745). [Hard] [asked: common]

use std::collections::VecDeque;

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
// Q6. Stream of Characters (LeetCode 1032): `query(c)` appends a letter to a stream and answers whether SOME word is a suffix of the stream so far.
// Approach A (reversed trie): store each word REVERSED; on every query walk the trie from the newest letter backwards through the stream;
// stop at a missing edge (so at most max_word_len steps) and answer true at any end marker. O(max_len) per query. Keep only the last max_len
// letters (a `VecDeque`) in production; the unbounded `Vec` here is for brevity.
// Approach B (Aho-Corasick automaton, see Q7): a single state advances one transition per letter: O(1) per query, no history needed.
// Rust wrinkle: iterate `hist.iter().rev()` and walk an arena `Vec<[u32; 26]>` (0 = none), exiting early with `return`; the AC version
// stores only a `usize` state, which is why it is the "stream" answer: no history, no lifetimes.
// Interviewer is testing: the REVERSE insight (suffix matching of a stream becomes prefix matching read backwards) and knowing AC exists.
// Mistakes: building a forward trie and scanning from the start of the stream (O(n) per query); not breaking on a missing child.
// Follow-ups: memory-bounded history; report WHICH word matched; unbounded alphabets (map children); thousands of patterns (AC).
// ---------------------------------------------------------------------------------------------------------------------
struct RevStream {
    go: Vec<[u32; 26]>,
    end: Vec<bool>,
    hist: Vec<u8>,
}
impl RevStream {
    fn new(words: &[String]) -> Self {
        let (mut go, mut end) = (vec![[0u32; 26]], vec![false]);
        for w in words {
            let mut cur = 0usize;
            for b in w.bytes().rev() {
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
        RevStream {
            go,
            end,
            hist: Vec::new(),
        }
    }
    fn query(&mut self, c: u8) -> bool {
        self.hist.push(c);
        let mut cur = 0usize;
        for &b in self.hist.iter().rev() {
            match self.go[cur][ix(b)] {
                0 => return false,
                n => cur = n as usize,
            }
            if self.end[cur] {
                return true;
            }
        }
        false
    }
}
/// Aho-Corasick automaton (also used by Q7): trie + failure links, turned into a full DFA so a step is one table lookup.
struct Aho {
    go: Vec<[u32; 26]>,
    fail: Vec<u32>,
    out: Vec<Vec<usize>>, // pattern ids ending exactly at this node
    link: Vec<u32>, // nearest proper fail-ancestor that has output (0 = none): "dictionary suffix link"
    any: Vec<bool>, // some pattern ends at this node or on its fail chain
}
impl Aho {
    // `c` is a letter that indexes two rows at once (`go[u][c]` and `go[fail[u]][c]`), so a range loop is clearest
    #[allow(clippy::needless_range_loop)]
    fn new(pats: &[String]) -> Self {
        let (mut go, mut out) = (vec![[0u32; 26]], vec![Vec::new()]);
        for (id, p) in pats.iter().enumerate() {
            let mut cur = 0usize;
            for b in p.bytes() {
                let c = ix(b);
                if go[cur][c] == 0 {
                    go.push([0; 26]);
                    out.push(Vec::new());
                    let n = (go.len() - 1) as u32;
                    go[cur][c] = n;
                }
                cur = go[cur][c] as usize;
            }
            out[cur].push(id);
        }
        let n = go.len();
        let (mut fail, mut link, mut any) = (vec![0u32; n], vec![0u32; n], vec![false; n]);
        let mut q = VecDeque::new();
        for c in 0..26 {
            let v = go[0][c] as usize;
            if v != 0 {
                any[v] = !out[v].is_empty();
                q.push_back(v);
            }
        }
        while let Some(u) = q.pop_front() {
            for c in 0..26 {
                let v = go[u][c] as usize;
                let f = go[fail[u] as usize][c]; // fail[u] is shallower: its row is already a complete DFA row
                if v != 0 {
                    fail[v] = f;
                    let fv = f as usize;
                    link[v] = if out[fv].is_empty() { link[fv] } else { f };
                    any[v] = !out[v].is_empty() || any[fv];
                    q.push_back(v);
                } else {
                    go[u][c] = f; // missing edge: behave like the failure state
                }
            }
        }
        Aho {
            go,
            fail,
            out,
            link,
            any,
        }
    }
    fn step(&self, state: usize, b: u8) -> usize {
        self.go[state][ix(b)] as usize
    }
    /// All (end index, pattern id) occurrences, sorted.
    fn find_all(&self, text: &str) -> Vec<(usize, usize)> {
        let (mut st, mut res) = (0usize, Vec::new());
        for (i, b) in text.bytes().enumerate() {
            st = self.step(st, b);
            let mut s = if self.out[st].is_empty() {
                self.link[st] as usize
            } else {
                st
            };
            while s != 0 {
                res.extend(self.out[s].iter().map(|&id| (i, id)));
                s = self.link[s] as usize;
            }
        }
        res.sort();
        res
    }
}
fn q6() {
    let words: Vec<String> = ["cd", "f", "kl"].map(String::from).to_vec();
    let mut s = RevStream::new(&words);
    let got: Vec<bool> = "abcdefghijkl".bytes().map(|c| s.query(c)).collect();
    assert_eq!(
        got,
        vec![
            false, false, false, true, false, true, false, false, false, false, false, true
        ]
    );
    let mut r = Rng(0x6666_0606_0606_6666);
    for _ in 0..2000 {
        let words: Vec<String> = (0..1 + r.range(5))
            .map(|_| gen_word(&mut r, 4, 3))
            .collect();
        let (mut rs, aho, mut state, mut stream) = (
            RevStream::new(&words),
            Aho::new(&words),
            0usize,
            String::new(),
        );
        for _ in 0..30 {
            let c = b'a' + r.range(3) as u8;
            stream.push(c as char);
            let want = words.iter().any(|w| stream.ends_with(w.as_str()));
            assert_eq!(rs.query(c), want, "reversed trie {stream}");
            state = aho.step(state, c);
            assert_eq!(aho.any[state], want, "aho-corasick {stream}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. Aho-Corasick: report every occurrence of every pattern in a text in a single pass.
// Approach: build the trie of patterns; BFS to compute a FAILURE link for each node (longest proper suffix of its string that is also a trie
// prefix) and fold it into a complete DFA (`go[u][c] = go[fail[u]][c]` when the edge is missing). Scanning is then one lookup per text byte,
// and matches are reported by following DICTIONARY-SUFFIX links (nodes with output on the fail chain), so work is O(text + matches).
// Build O(total pattern chars * alphabet). Versus naive search of every pattern: O(text * patterns * len).
// Rust wrinkle: the arena (parallel `Vec`s indexed by node id, `u32` links) sidesteps the cyclic-graph problem: failure links form cycles/DAG
// edges that `Box` or `&` cannot express, and `Rc<RefCell>` would be noise. Process BFS order so `go[fail[u]]` is final before it is read.
// Interviewer is testing: explaining WHY the failure link of a child is `go[fail[parent]][c]`, the dictionary-link trick, and complexity.
// Mistakes: forgetting dictionary links (misses patterns that are suffixes of longer ones, like "he" inside "she"); building the DFA in DFS order.
// Follow-ups: overlapping vs leftmost-longest matches; case-insensitive matching; Unicode (byte automaton); the `aho-corasick` crate in production.
// ---------------------------------------------------------------------------------------------------------------------
fn naive_find_all(text: &str, pats: &[String]) -> Vec<(usize, usize)> {
    let mut res = Vec::new();
    for (id, p) in pats.iter().enumerate() {
        for end in p.len()..=text.len() {
            if text[..end].ends_with(p.as_str()) {
                res.push((end - 1, id));
            }
        }
    }
    res.sort();
    res
}
fn q7() {
    let pats: Vec<String> = ["he", "she", "his", "hers"].map(String::from).to_vec();
    let aho = Aho::new(&pats);
    // "ushers": she@3, he@3, hers@5 (end indices)
    assert_eq!(aho.find_all("ushers"), vec![(3, 0), (3, 1), (5, 3)]);
    let mut r = Rng(0x7777_AC0C_0000_0007);
    for _ in 0..2000 {
        let pats: Vec<String> = (0..1 + r.range(6))
            .map(|_| {
                let a = 2 + r.range(2);
                gen_word(&mut r, 4, a)
            })
            .collect(); // duplicates and nested patterns happen
        let text: String = (0..r.range(25))
            .map(|_| (b'a' + r.range(3) as u8) as char)
            .collect();
        assert_eq!(
            Aho::new(&pats).find_all(&text),
            naive_find_all(&text, &pats),
            "{pats:?} in {text}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q8. Prefix and Suffix Search (LeetCode 745): WordFilter(words); f(prefix, suffix) returns the LARGEST index of a word having both, or -1.
// Approach A (brute): scan words from the end: O(n * L) per query. Approach B (suffix{word trick): for every word insert ALL strings
// `suffix + '{' + word` into one trie ('{' is the char after 'z', a separator) and store the word's index in every node on the path (later
// indices overwrite, giving the max). A query walks `suffix + '{' + prefix`. Insert O(L^2) per word, query O(|prefix| + |suffix|).
// Alternative: two tries (prefix trie, reversed-suffix trie) with index sets intersected: more memory and a set intersection per query.
// Rust wrinkle: 27-way arena nodes `[u32; 27]` (Default works up to 32), `b'{' - b'a' == 26` so the separator maps to slot 26 with the same `ix()`.
// Interviewer is testing: encoding two constraints in ONE path with a separator, and why overwriting index at each node gives "latest".
// Mistakes: no separator (a suffix and prefix could blend); storing indices in a Vec per node (memory blow-up) when only the max is needed.
// Follow-ups: memoize repeated queries (HashMap<(prefix, suffix)>); weights instead of indices; updates (needs per-node multiset).
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct PsNode {
    kids: [u32; 27],
    best: i32,
}
struct WordFilter {
    nodes: Vec<PsNode>,
}
impl WordFilter {
    fn new(words: &[String]) -> Self {
        let mut nodes = vec![PsNode {
            kids: [0; 27],
            best: -1,
        }];
        for (i, w) in words.iter().enumerate() {
            for s in 0..=w.len() {
                let key = format!("{}{{{}", &w[s..], w);
                let mut cur = 0usize;
                nodes[0].best = i as i32;
                for b in key.bytes() {
                    let c = ix(b);
                    if nodes[cur].kids[c] == 0 {
                        nodes.push(PsNode {
                            kids: [0; 27],
                            best: -1,
                        });
                        let id = (nodes.len() - 1) as u32;
                        nodes[cur].kids[c] = id;
                    }
                    cur = nodes[cur].kids[c] as usize;
                    nodes[cur].best = i as i32; // indices arrive in increasing order, so this is a running max
                }
            }
        }
        WordFilter { nodes }
    }
    fn f(&self, prefix: &str, suffix: &str) -> i32 {
        let mut cur = 0usize;
        for b in format!("{suffix}{{{prefix}").bytes() {
            match self.nodes[cur].kids[ix(b)] {
                0 => return -1,
                n => cur = n as usize,
            }
        }
        self.nodes[cur].best
    }
}
fn q8() {
    let wf = WordFilter::new(&["apple".to_string()]);
    assert_eq!(wf.f("a", "e"), 0);
    assert_eq!(wf.f("b", ""), -1);
    let mut r = Rng(0x8888_0F0F_8888_0F0F);
    for _ in 0..2000 {
        let words: Vec<String> = (0..1 + r.range(8))
            .map(|_| gen_word(&mut r, 5, 3))
            .collect(); // duplicates allowed: the later index wins
        let wf = WordFilter::new(&words);
        for _ in 0..10 {
            let (p, s) = (gen_word(&mut r, 3, 3), gen_word(&mut r, 3, 3));
            let (p, s) = (
                if r.range(5) == 0 { String::new() } else { p },
                if r.range(5) == 0 { String::new() } else { s },
            );
            let want = words
                .iter()
                .rposition(|w| w.starts_with(p.as_str()) && w.ends_with(s.as_str()))
                .map_or(-1, |i| i as i32);
            assert_eq!(wf.f(&p, &s), want, "{words:?} {p}/{s}");
        }
    }
}

fn main() {
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
    q8();
    println!("Q8: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aho_corasick_finds_overlapping_matches_like_the_naive_scan() {
        let pats: Vec<String> = ["he", "she", "his", "hers"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        let mut fast = Aho::new(&pats).find_all("ushers");
        let mut slow = naive_find_all("ushers", &pats);
        fast.sort();
        slow.sort();
        assert_eq!(fast, slow);
        assert_eq!(fast.len(), 3, "she, he and hers");
    }

    #[test]
    fn stream_answers_after_each_letter() {
        let words: Vec<String> = ["cd", "f", "kl"].iter().map(|w| w.to_string()).collect();
        let mut s = RevStream::new(&words);
        let got: Vec<bool> = "abcdefghijkl".bytes().map(|c| s.query(c)).collect();
        let hits: Vec<usize> = got
            .iter()
            .enumerate()
            .filter(|(_, h)| **h)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(hits, [3, 5, 11]);
    }
}
