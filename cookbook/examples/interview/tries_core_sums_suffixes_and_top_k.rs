//! RECIPE 4746 (interview): trie interview questions in Rust: Map Sum Pairs, counting distinct substrings (suffix trie, suffix array, suffix automaton), top-k autocomplete.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 677 and the top-k idea of 642) and autocomplete, substring statistics and prefix aggregates.   Run: cargo run --release --example tries_core_sums_suffixes_and_top_k
//! COMMON USES: prefix sums over keys, substring statistics, autocomplete with per-node top-k caches, ranking by frequency.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/search_vectors/autocomplete_engine.rs, examples/interview/tries_core_questions.rs (the trie this file borrows)
//! Part 3 of 6 of the core trie questions. Before: tries_core_search_tricks.rs (Q4-Q7). Next: tries_core_typing_and_spelling.rs (Q11-Q14).
//!
//! QUESTION BANK
//! Q8. Map Sum Pairs: insert(key, val) with overwrite, sum(prefix) (LeetCode 677). [Medium] [asked: common]
//! Q9. Count the distinct substrings of a string with a suffix trie; why are a suffix array and a suffix automaton better? [Hard] [asked: occasional]
//! Q10. Autocomplete: top-k most frequent words for a prefix, with a per-node top-k cache versus DFS plus a heap (LeetCode 642 idea). [Hard] [asked: very common]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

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
fn rand_prefix(r: &mut Rng, w: &str) -> String {
    let n = w.chars().count();
    w.chars().take(r.range(n + 1)).collect()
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
// Q8. Map Sum Pairs (LeetCode 677): insert(key, val) overwrites; sum(prefix) = sum of values of keys with that prefix.
// Approach: each node stores the sum of values below it. Overwriting must add the DELTA (new - old), so keep a side HashMap key -> value.
// insert O(|key|), sum O(|prefix|). Naive: scan all keys per query, O(n * L).
// Rust wrinkle: `HashMap::insert` returns the old value (`Option<i64>`), which is exactly the delta you need: `val - old.unwrap_or(0)`.
// Interviewer is testing: the overwrite subtlety (adding val twice is the classic bug) and aggregate-in-node as a general pattern.
// Mistakes: adding the full new value on overwrite; not storing old values; summing in the DFS at query time (slow).
// Follow-ups: delete a key (subtract its value); max over a prefix (needs a heap/multiset per node, or recompute); count instead of sum.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct SumNode {
    kids: [Option<Box<SumNode>>; 26],
    sum: i64,
}
#[derive(Default)]
struct MapSum {
    root: SumNode,
    vals: HashMap<String, i64>,
}
impl MapSum {
    fn insert(&mut self, key: &str, val: i64) {
        let delta = val - self.vals.insert(key.to_string(), val).unwrap_or(0);
        let mut cur = &mut self.root;
        cur.sum += delta;
        for b in key.bytes() {
            cur = cur.kids[ix(b)].get_or_insert_with(Default::default);
            cur.sum += delta;
        }
    }
    fn sum(&self, prefix: &str) -> i64 {
        let mut cur = &self.root;
        for b in prefix.bytes() {
            match cur.kids[ix(b)].as_deref() {
                Some(n) => cur = n,
                None => return 0,
            }
        }
        cur.sum
    }
}
fn q8() {
    let mut m = MapSum::default();
    m.insert("apple", 3);
    assert_eq!(m.sum("ap"), 3);
    m.insert("app", 2);
    assert_eq!(m.sum("ap"), 5);
    m.insert("apple", 2); // overwrite: 3 -> 2
    assert_eq!(m.sum("ap"), 4);
    assert_eq!(m.sum("b"), 0);
    let mut r = Rng(0x8888_0808_8888_0808);
    for _ in 0..2000 {
        let (mut m, mut o) = (MapSum::default(), BTreeMap::<String, i64>::new());
        for _ in 0..25 {
            if r.range(2) == 0 {
                let (k, v) = (gen_word(&mut r, 4, 3), r.range(21) as i64 - 10);
                m.insert(&k, v);
                o.insert(k, v);
            } else {
                let p = gen_word(&mut r, 3, 3);
                assert_eq!(
                    m.sum(&p),
                    o.iter()
                        .filter(|(k, _)| k.starts_with(&p))
                        .map(|(_, v)| v)
                        .sum::<i64>()
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q9. Count distinct substrings of a string. Suffix trie vs suffix array vs suffix automaton.
// Approach A (suffix trie): insert every suffix into a trie; every node (except the root) is one distinct substring. O(n^2) time AND space.
// Approach B (suffix array + LCP): sort suffixes; distinct = n(n+1)/2 - sum(lcp of neighbours). Kasai builds the LCP in O(n); the sort here
// is the simple O(n^2 log n) one (SA-IS or doubling gets O(n) / O(n log n)). Approach C (suffix automaton): after construction,
// distinct = sum over states of len[v] - len[link[v]]; O(n * alphabet) time, at most 2n states, online (append a char at a time).
// Rust wrinkle: automaton states are arena indices in parallel `Vec`s; `usize::MAX` marks the root's missing link; cloning a state is
// `next.push(next[q])` because `[usize; 26]` is Copy (the same fact that made `[0u32; 26]` fine in Q3).
// Interviewer is testing: knowing a naive trie is quadratic and naming the better structure; a clean count identity.
// Mistakes: counting nodes including the root; building suffix tries for n = 10^5 (10^10 nodes).
// Follow-ups: k-th smallest distinct substring; longest repeated substring (max LCP); count occurrences of each substring (automaton endpos).
// ---------------------------------------------------------------------------------------------------------------------
fn distinct_suffix_trie(s: &str) -> usize {
    let mut t = ArrTrie::default();
    for i in 0..s.len() {
        t.insert(&s[i..]);
    }
    t.nodes() - 1
}
fn distinct_suffix_array(s: &str) -> usize {
    let b = s.as_bytes();
    let n = b.len();
    let mut sa: Vec<usize> = (0..n).collect();
    sa.sort_by(|&x, &y| b[x..].cmp(&b[y..]));
    let mut rank = vec![0; n];
    for (i, &p) in sa.iter().enumerate() {
        rank[p] = i;
    }
    let (mut lcp_sum, mut h) = (0, 0usize);
    for i in 0..n {
        // Kasai: lcp[rank[i]] >= lcp[rank[i-1]] - 1, so h only ever decreases by one per step: O(n) total
        if rank[i] > 0 {
            let j = sa[rank[i] - 1];
            while i + h < n && j + h < n && b[i + h] == b[j + h] {
                h += 1;
            }
            lcp_sum += h;
            h = h.saturating_sub(1);
        } else {
            h = 0;
        }
    }
    n * (n + 1) / 2 - lcp_sum
}
fn distinct_suffix_automaton(s: &str) -> usize {
    let (mut len, mut link, mut next) = (vec![0usize], vec![usize::MAX], vec![[0usize; 26]]); // transition 0 = none: the root is never a target
    let mut last = 0;
    for b in s.bytes() {
        let c = ix(b);
        let cur = len.len();
        len.push(len[last] + 1);
        link.push(0);
        next.push([0; 26]);
        let mut p = Some(last);
        while let Some(x) = p {
            if next[x][c] != 0 {
                break;
            }
            next[x][c] = cur;
            p = (link[x] != usize::MAX).then(|| link[x]);
        }
        if let Some(x) = p {
            let q = next[x][c];
            if len[x] + 1 == len[q] {
                link[cur] = q;
            } else {
                let clone = len.len();
                len.push(len[x] + 1);
                link.push(link[q]);
                next.push(next[q]);
                let mut p2 = Some(x);
                while let Some(y) = p2 {
                    if next[y][c] != q {
                        break;
                    }
                    next[y][c] = clone;
                    p2 = (link[y] != usize::MAX).then(|| link[y]);
                }
                link[q] = clone;
                link[cur] = clone;
            }
        }
        last = cur;
    }
    (1..len.len()).map(|v| len[v] - len[link[v]]).sum()
}
fn q9() {
    for (s, want) in [("", 0), ("a", 1), ("aaa", 3), ("abab", 7), ("banana", 15)] {
        assert_eq!(distinct_suffix_trie(s), want, "{s}");
        assert_eq!(distinct_suffix_array(s), want, "{s}");
        assert_eq!(distinct_suffix_automaton(s), want, "{s}");
    }
    let mut r = Rng(0x9999_0000_ABCD_EF99);
    for _ in 0..2000 {
        let s = if r.range(10) == 0 {
            String::new()
        } else {
            {
                let a = 2 + r.range(2);
                gen_word(&mut r, 16, a)
            }
        };
        let want = (0..s.len())
            .flat_map(|i| (i + 1..=s.len()).map(move |j| (i, j)))
            .map(|(i, j)| &s[i..j])
            .collect::<HashSet<_>>()
            .len();
        assert_eq!(distinct_suffix_trie(&s), want, "{s}");
        assert_eq!(distinct_suffix_array(&s), want, "{s}");
        assert_eq!(distinct_suffix_automaton(&s), want, "{s}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Autocomplete: the top-k most frequent words for a prefix (ties: alphabetical).
// Approach A (per-node cache): every node keeps its subtree's best k (count, word); insert updates the k-lists along the path; a query is
// O(|prefix| + k). Memory O(nodes * k * word length) and updates cost O(|word| * k log k), so it suits read-heavy, mostly static data.
// Approach B (DFS + heap): find the prefix node, DFS the whole subtree keeping a min-heap of size k. Query O(subtree size * log k), no extra
// memory, simple updates. Production engines mix: cache for short hot prefixes, DFS for long cold ones.
// Rust wrinkle: ranking key `(count, Reverse(word))`: bigger is better, so ties prefer the alphabetically smaller word; wrap in `Reverse` to
// make `BinaryHeap` (a max-heap) behave as a min-heap that evicts the worst; `into_sorted_vec()` of Reverse items comes out best-first.
// Interviewer is testing: the complexity trade-off discussion, correct tie-breaking, heap direction.
// Mistakes: sorting the whole subtree (O(m log m)); max-heap of size k evicting the best; comparing by count only (non-deterministic ties).
// Follow-ups: counts that change online (update lists on every increment), typo tolerance (Q14), personalization, sharding by prefix.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct TopNode {
    kids: [Option<Box<TopNode>>; 26],
    count: Option<u32>,      // Some(freq) if a word ends here
    top: Vec<(u32, String)>, // approach A: best k words in this subtree, best first
}
struct Autocomplete {
    root: TopNode,
    k: usize,
}
fn better(a: &(u32, String), b: &(u32, String)) -> std::cmp::Ordering {
    b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1))
}
impl Autocomplete {
    fn new(k: usize) -> Self {
        Autocomplete {
            root: TopNode::default(),
            k,
        }
    }
    fn insert(&mut self, w: &str, count: u32) {
        let k = self.k;
        let mut cur = &mut self.root;
        let touch = |n: &mut TopNode| {
            n.top.push((count, w.to_string()));
            n.top.sort_by(better);
            n.top.truncate(k);
        };
        touch(cur);
        for b in w.bytes() {
            cur = cur.kids[ix(b)].get_or_insert_with(Default::default);
            touch(cur);
        }
        cur.count = Some(count);
    }
    fn find(&self, p: &str) -> Option<&TopNode> {
        let mut cur = &self.root;
        for b in p.bytes() {
            cur = cur.kids[ix(b)].as_deref()?;
        }
        Some(cur)
    }
    fn top_cached(&self, p: &str) -> Vec<String> {
        self.find(p)
            .map_or_else(Vec::new, |n| n.top.iter().map(|x| x.1.clone()).collect())
    }
    fn top_dfs(&self, p: &str) -> Vec<String> {
        fn go(
            n: &TopNode,
            path: &mut String,
            heap: &mut BinaryHeap<Reverse<(u32, Reverse<String>)>>,
            k: usize,
        ) {
            if let Some(c) = n.count {
                heap.push(Reverse((c, Reverse(path.clone()))));
                if heap.len() > k {
                    heap.pop(); // evict the current worst
                }
            }
            for (i, kid) in n.kids.iter().enumerate() {
                if let Some(kid) = kid {
                    path.push((b'a' + i as u8) as char);
                    go(kid, path, heap, k);
                    path.pop();
                }
            }
        }
        let mut heap = BinaryHeap::new();
        if let Some(n) = self.find(p) {
            go(n, &mut p.to_string(), &mut heap, self.k);
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|Reverse((_, Reverse(w)))| w)
            .collect()
    }
}
fn q10() {
    let mut ac = Autocomplete::new(2);
    for (w, c) in [
        ("i love you", 5),
        ("island", 3),
        ("iroman", 2),
        ("i love leetcode", 2),
    ] {
        // spaces are outside a-z: use letters only for the trie
        ac.insert(&w.replace(' ', ""), c);
    }
    assert_eq!(
        ac.top_cached("i"),
        vec!["iloveyou".to_string(), "island".to_string()]
    );
    assert_eq!(ac.top_dfs("i"), ac.top_cached("i"));
    assert!(ac.top_cached("zzz").is_empty() && ac.top_dfs("zzz").is_empty());
    let mut r = Rng(0xA10A_10A1_0A10_A10A);
    for _ in 0..2000 {
        let k = 1 + r.range(4);
        let mut freq = BTreeMap::<String, u32>::new();
        for _ in 0..1 + r.range(14) {
            freq.insert(gen_word(&mut r, 5, 3), 1 + r.range(5) as u32);
        }
        let mut ac = Autocomplete::new(k);
        for (w, &c) in &freq {
            ac.insert(w, c);
        }
        for _ in 0..8 {
            let p = {
                let q = gen_word(&mut r, 5, 3);
                rand_prefix(&mut r, &q)
            };
            let mut all: Vec<(u32, String)> = freq
                .iter()
                .filter(|(w, _)| w.starts_with(&p))
                .map(|(w, &c)| (c, w.clone()))
                .collect();
            all.sort_by(better);
            let want: Vec<String> = all.into_iter().take(k).map(|x| x.1).collect();
            assert_eq!(ac.top_cached(&p), want, "cached {p}");
            assert_eq!(ac.top_dfs(&p), want, "dfs {p}");
        }
    }
}

fn main() {
    q8();
    println!("Q8: ok");
    q9();
    println!("Q9: ok");
    q10();
    println!("Q10: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_sum_overwrites_a_key() {
        let mut m = MapSum::default();
        m.insert("apple", 3);
        assert_eq!(m.sum("ap"), 3);
        m.insert("app", 2);
        m.insert("apple", 5);
        assert_eq!(m.sum("ap"), 7);
        assert_eq!(m.sum("b"), 0);
    }

    #[test]
    fn three_ways_count_the_same_substrings() {
        // "aab": a, b, aa, ab, aab
        for s in ["aab", "banana", ""] {
            let want = distinct_suffix_trie(s);
            assert_eq!(distinct_suffix_array(s), want);
            assert_eq!(distinct_suffix_automaton(s), want);
        }
        assert_eq!(distinct_suffix_trie("aab"), 5);
    }
}
