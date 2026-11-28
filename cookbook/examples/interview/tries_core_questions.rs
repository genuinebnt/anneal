//! RECIPE 630 (interview): trie interview questions in Rust: three ways to build the same trie (array children, HashMap children, an arena of u32 indices).
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode 208, Implement Trie) and any code that stores words for lookup, prefix counts and deletion.   Run: cargo run --release --example tries_core_questions
//! COMMON USES: dictionary lookups, prefix counts, deleting words with pruning, choosing a node layout for memory and speed.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/data_structures/trie_radix.rs, examples/search_vectors/autocomplete_engine.rs, examples/interview/tries_advanced_questions.rs (Word Search II, the first of the advanced trie questions)
//! Part 1 of 6 of the core trie questions. Next: tries_core_search_tricks.rs (Q4-Q7).
//!
//! QUESTION BANK
//! Q1. Implement a Trie with insert, search, starts_with, count of words with a prefix, and delete (array children). [Medium] [asked: very common]
//! Q2. Implement the same Trie with HashMap children so it handles any char, not just a-z. [Medium] [asked: very common]
//! Q3. Implement the same Trie as an arena: nodes in a Vec, children are u32 indices. Why would you? [Medium] [asked: common]

use std::collections::{BTreeSet, HashMap};
use std::mem::size_of;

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
trait PrefixSet {
    fn ins(&mut self, w: &str) -> bool;
    fn has(&self, w: &str) -> bool;
    fn pre(&self, p: &str) -> bool;
    fn cnt(&self, p: &str) -> usize;
}
/// Differential test: 2000 random sets, every operation compared with a `BTreeSet<String>` oracle.
fn check_prefix_set<T: PrefixSet + Default>(seed: u64, mk: &dyn Fn(&mut Rng) -> String) {
    let mut r = Rng(seed);
    for _ in 0..2000 {
        let (mut t, mut o) = (T::default(), BTreeSet::<String>::new());
        for _ in 0..12 {
            let w = mk(&mut r);
            assert_eq!(t.ins(&w), o.insert(w.clone()), "insert {w}");
        }
        let mut queries: Vec<String> = (0..10).map(|_| mk(&mut r)).collect();
        for _ in 0..6 {
            let w = o.iter().nth(r.range(o.len())).unwrap().clone();
            queries.push(w); // known members
        }
        for q in queries {
            let p = rand_prefix(&mut r, &q);
            assert_eq!(t.has(&q), o.contains(&q), "has {q}");
            assert_eq!(t.pre(&p), o.iter().any(|w| w.starts_with(&p)), "pre {p}");
            assert_eq!(
                t.cnt(&p),
                o.iter().filter(|w| w.starts_with(p.as_str())).count(),
                "cnt {p}"
            );
            assert_eq!(
                t.cnt(&q),
                o.iter().filter(|w| w.starts_with(q.as_str())).count(),
                "cnt {q}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Implement a Trie (array children) with insert / search / starts_with / count_prefix / delete.
// Approach: one node per character; `end` marks a word; `pass` counts words through the node, so count_prefix is O(|p|) and delete can
// prune a branch the moment its pass count hits zero. Time O(|word|) per op; space O(total characters * 26 pointers) worst case.
// Rust wrinkle: `[None; 26]` does NOT compile for `Option<Box<Node>>` (the repeat expression needs `Copy`, or a `const` item). Three fixes:
// `std::array::from_fn(|_| None)`, `[const { None }; 26]`, or simply `#[derive(Default)]` (arrays up to 32 implement Default).
// Walking and inserting: `cur = cur.kids[i].get_or_insert_with(Default::default)` reassigns a `&mut` cursor each step, which NLL accepts
// because the old borrow is dead when the new one starts. Reading uses `as_deref()` and `?` to bail out on a missing edge.
// Interviewer is testing: node design, end-of-word flag vs "is a prefix", delete that does not break sibling words.
// Mistakes: deleting by clearing `end` only (leaks nodes); unwrapping a missing child; mixing up starts_with("") (true) and search("") (false).
// Follow-ups: iterative Drop for deep tries (recursive Drop can overflow on a million-char word); case-insensitive; thread-safe version.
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
impl PrefixSet for ArrTrie {
    fn ins(&mut self, w: &str) -> bool {
        self.insert(w)
    }
    fn has(&self, w: &str) -> bool {
        self.search(w)
    }
    fn pre(&self, p: &str) -> bool {
        self.starts_with(p)
    }
    fn cnt(&self, p: &str) -> usize {
        self.count_prefix(p)
    }
}
fn q1() {
    let mut t = ArrTrie::default();
    assert!(t.insert("apple") && !t.insert("apple"));
    assert!(t.search("apple") && !t.search("app") && t.starts_with("app"));
    assert!(t.insert("app") && t.search("app"));
    assert_eq!(t.count_prefix("app"), 2);
    assert_eq!(t.count_prefix(""), 2);
    assert!(!t.search("")); // the empty word was never inserted
    assert!(t.delete("apple") && !t.search("apple") && t.search("app") && !t.delete("apple"));
    assert_eq!(t.nodes(), 4); // root + a,p,p: the "le" tail was pruned
    assert!(t.delete("app") && t.nodes() == 1);
    check_prefix_set::<ArrTrie>(0x1234_5678_9ABC_DEF1, &|r| gen_word(r, 6, 3));
    // delete verified against an oracle too: random insert/delete mix, node count equals a freshly built trie
    let mut r = Rng(0xD1E7_E000_0000_0001);
    for _ in 0..2000 {
        let (mut t, mut o) = (ArrTrie::default(), BTreeSet::<String>::new());
        for _ in 0..30 {
            let w = gen_word(&mut r, 5, 3);
            if r.range(3) == 0 {
                assert_eq!(t.delete(&w), o.remove(&w));
            } else {
                assert_eq!(t.insert(&w), o.insert(w.clone()));
            }
        }
        let mut fresh = ArrTrie::default();
        for w in &o {
            fresh.insert(w);
        }
        assert_eq!(
            t.nodes(),
            fresh.nodes(),
            "delete must prune exactly the dead branches"
        );
        assert_eq!(t.count_prefix(""), o.len());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q2. The same Trie with HashMap children (any `char`).
// Approach: `children: HashMap<char, Node>`; the node OWNS its children by value (no Box needed, the map is the indirection). Memory is
// proportional to edges actually present, not 26 slots per node; lookups pay a hash. BTreeMap instead gives sorted iteration for free.
// Rust wrinkle: insert is `cur = cur.children.entry(c).or_default();`: entry API creates the child if missing and hands back `&mut Node`,
// the one-liner interviewers love. Read-only walk: `cur = cur.children.get(&c)?;`. A `while let Some(n) = cur.children.get_mut(..)` insert
// loop fights the borrow checker (conditional return of a borrow), which is why `entry` is the idiom.
// Interviewer is testing: choosing a child container by alphabet size, entry API fluency, generics over the key (`K: Hash + Eq`).
// Mistakes: `get(&c).unwrap_or(&Node::default())` (temporary dropped), cloning nodes to dodge the borrow checker.
// Follow-ups: make it generic over `K` so it indexes `Vec<u32>` token sequences or path segments (routers); sorted words via BTreeMap.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct MapTrie {
    kids: HashMap<char, MapTrie>,
    end: bool,
    pass: usize,
}
impl MapTrie {
    fn find(&self, w: &str) -> Option<&MapTrie> {
        let mut cur = self;
        for c in w.chars() {
            cur = cur.kids.get(&c)?;
        }
        Some(cur)
    }
    fn insert(&mut self, w: &str) -> bool {
        if self.find(w).is_some_and(|n| n.end) {
            return false;
        }
        let mut cur = &mut *self;
        cur.pass += 1;
        for c in w.chars() {
            cur = cur.kids.entry(c).or_default();
            cur.pass += 1;
        }
        cur.end = true;
        true
    }
    fn words_with_prefix(&self, p: &str) -> Vec<String> {
        fn go(n: &MapTrie, path: &mut String, out: &mut Vec<String>) {
            if n.end {
                out.push(path.clone());
            }
            for (&c, k) in &n.kids {
                path.push(c);
                go(k, path, out);
                path.pop();
            }
        }
        let mut out = Vec::new();
        if let Some(n) = self.find(p) {
            go(n, &mut p.to_string(), &mut out);
        }
        out.sort(); // HashMap order is arbitrary: sort before comparing or printing
        out
    }
    fn nodes(&self) -> usize {
        1 + self.kids.values().map(|k| k.nodes()).sum::<usize>()
    }
}
impl PrefixSet for MapTrie {
    fn ins(&mut self, w: &str) -> bool {
        self.insert(w)
    }
    fn has(&self, w: &str) -> bool {
        self.find(w).is_some_and(|n| n.end)
    }
    fn pre(&self, p: &str) -> bool {
        self.find(p).is_some()
    }
    fn cnt(&self, p: &str) -> usize {
        self.find(p).map_or(0, |n| n.pass)
    }
}
fn q2() {
    check_prefix_set::<MapTrie>(0xAAAA_BBBB_CCCC_0001, &|r| gen_word(r, 6, 3));
    // arbitrary chars, and the enumeration matches the oracle
    let alpha = ['x', 'é', '日', '🦀', 'Z'];
    let mk = |r: &mut Rng| -> String {
        (0..1 + r.range(4))
            .map(|_| alpha[r.range(alpha.len())])
            .collect()
    };
    check_prefix_set::<MapTrie>(0xAAAA_BBBB_CCCC_0002, &mk);
    let mut r = Rng(0xABCD_EF01_2345_6789);
    for _ in 0..500 {
        let (mut t, mut o) = (MapTrie::default(), BTreeSet::new());
        for _ in 0..15 {
            let w = mk(&mut r);
            t.insert(&w);
            o.insert(w);
        }
        let p = {
            let q = mk(&mut r);
            rand_prefix(&mut r, &q)
        };
        let want: Vec<String> = o.iter().filter(|w| w.starts_with(&p)).cloned().collect();
        assert_eq!(t.words_with_prefix(&p), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. The same Trie as an arena: `Vec<Node>` with u32 child indices.
// Approach: all nodes in one Vec; 0 is the root and never a child, so `0` can mean "no child" and the node is `Copy`-friendly
// (`[0u32; 26]`, no Option, no Box). One allocation, cache-friendly, trivially serializable, cheap to drop (no recursive Drop).
// Cost: no real per-node free (use a free list or tombstone), indices instead of references (a bug is a wrong index, not a compile error).
// Rust wrinkle: `self.nodes[cur].kids[i]` is read first (a Copy u32), THEN `self.nodes.push(..)`: you cannot hold `&mut self.nodes[cur]`
// across a push (it may reallocate). Read the index out, mutate after: this is the whole borrow-checker story of arenas.
// Interviewer is testing: whether you can build it without Box/Rc, and trade-off talk (locality, Drop, serialization, 4 vs 8 byte links).
// Mistakes: holding a reference across `push`; using index 0 as both root and "none" without noticing the root can never be a child.
// Follow-ups: free list for delete; compact to a sorted array of (byte, child) per node for sparse alphabets; mmap-friendly flat layout.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default, Clone, Copy)]
struct ArenaNode {
    kids: [u32; 26], // 0 = no child (the root is index 0 and is never a child)
    end: bool,
    pass: u32,
}
struct ArenaTrie {
    nodes: Vec<ArenaNode>,
}
impl Default for ArenaTrie {
    fn default() -> Self {
        ArenaTrie {
            nodes: vec![ArenaNode::default()],
        }
    }
}
impl ArenaTrie {
    fn find(&self, w: &str) -> Option<usize> {
        let mut cur = 0usize;
        for b in w.bytes() {
            match self.nodes[cur].kids[ix(b)] {
                0 => return None,
                n => cur = n as usize,
            }
        }
        Some(cur)
    }
    fn insert(&mut self, w: &str) -> bool {
        if self.find(w).is_some_and(|n| self.nodes[n].end) {
            return false;
        }
        let mut cur = 0usize;
        self.nodes[0].pass += 1;
        for b in w.bytes() {
            let mut nx = self.nodes[cur].kids[ix(b)] as usize; // read first ...
            if nx == 0 {
                self.nodes.push(ArenaNode::default()); // ... then push (may reallocate)
                nx = self.nodes.len() - 1;
                self.nodes[cur].kids[ix(b)] = nx as u32;
            }
            cur = nx;
            self.nodes[cur].pass += 1;
        }
        self.nodes[cur].end = true;
        true
    }
}
impl PrefixSet for ArenaTrie {
    fn ins(&mut self, w: &str) -> bool {
        self.insert(w)
    }
    fn has(&self, w: &str) -> bool {
        self.find(w).is_some_and(|n| self.nodes[n].end)
    }
    fn pre(&self, p: &str) -> bool {
        self.find(p).is_some()
    }
    fn cnt(&self, p: &str) -> usize {
        self.find(p).map_or(0, |n| self.nodes[n].pass as usize)
    }
}
fn q3() {
    check_prefix_set::<ArenaTrie>(0x3333_4444_5555_0003, &|r| gen_word(r, 6, 3));
    // same structure as the boxed trie: identical node counts
    let mut r = Rng(0x0303_0303_0303_0303);
    let (mut a, mut b) = (ArrTrie::default(), ArenaTrie::default());
    for _ in 0..500 {
        let w = gen_word(&mut r, 7, 4);
        a.insert(&w);
        b.insert(&w);
    }
    assert_eq!(a.nodes(), b.nodes.len());
    println!(
        "    Q3 sizes: boxed node {} B (+ a heap allocation each), arena node {} B (one Vec, u32 links)",
        size_of::<ANode>(),
        size_of::<ArenaNode>()
    );
    assert!(size_of::<ArenaNode>() < size_of::<ANode>());
}

fn main() {
    q1();
    println!("Q1: ok");
    q2();
    println!("Q2: ok");
    q3();
    println!("Q3: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_keeps_words_that_share_the_prefix() {
        let mut t = ArrTrie::default();
        for w in ["app", "apple", "apt"] {
            assert!(t.insert(w));
        }
        assert!(
            !t.insert("app"),
            "a second insert of the same word is a no-op"
        );
        assert_eq!(t.count_prefix("ap"), 3);
        assert!(t.delete("apple"));
        assert!(!t.delete("apple"));
        assert!(t.search("app") && !t.search("apple"));
        assert_eq!(t.count_prefix("app"), 1);
    }

    #[test]
    fn map_children_take_any_char() {
        let mut t = MapTrie::default();
        t.insert("été");
        t.insert("étoile");
        assert_eq!(t.words_with_prefix("ét").len(), 2);
    }
}
