//! RECIPE 4748 (interview): trie interview questions in Rust: compress a trie into a radix (Patricia) tree, and trie vs hash set vs sorted Vec for prefix queries.
//! LEVEL: advanced
//! Use in: system-design follow-ups to trie questions: choosing a prefix index for memory and speed, radix trees in routers and key-value stores.   Run: cargo run --release --example tries_core_variants_and_tradeoffs
//! COMMON USES: radix trees in routers and key-value stores, choosing a prefix index by memory and speed, binary search for prefix ranges.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/data_structures/trie_radix.rs, examples/interview/tries_core_questions.rs (the trie this file borrows)
//! Part 5 of 6 of the core trie questions. Before: tries_core_typing_and_spelling.rs (Q11-Q14). Next: tries_core_with_unicode_and_routes.rs (Q17-Q18).
//!
//! QUESTION BANK
//! Q15. Compress a trie into a radix (Patricia) tree: split edges on insert, and prove it uses at most 2n nodes. [Hard] [asked: common]
//! Q16. Trie vs hash set vs sorted Vec: which wins for prefix queries, and what does each cost in memory? [Medium] [asked: common]

use std::collections::{BTreeSet, HashSet};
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

// ---------------------------------------------------------------------------------------------------------------------
// Borrowed from Q5 (tries_core_search_tricks.rs), where it is explained: `common_len`.
// ---------------------------------------------------------------------------------------------------------------------
fn common_len(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q15. Compress a trie into a radix (Patricia) tree.
// Approach: edges carry whole string labels; a node exists only where words end or branch. Insert walks to the edge sharing a first byte,
// takes the common prefix length, and SPLITS the edge when the label only partly matches (new middle node, old child hangs below it).
// Bound: every internal node either ends a word or has >= 2 children, so a radix tree over n words has at most 2n nodes (root included),
// no matter how long the words are, while a plain trie has up to total-characters nodes. Lookups stay O(|word|).
// Rust wrinkle: splitting needs the old (label, child) out of the Vec slot while you build the middle node:
// `std::mem::replace(&mut self.kids[i], placeholder)` is the standard trick (take by value without cloning the subtree).
// This sample is ASCII; for general UTF-8 split only at char boundaries (`is_char_boundary`).
// Interviewer is testing: the split case analysis (full match / partial match / no match), the 2n bound, and prefix queries ending mid-edge.
// Mistakes: matching the whole label or nothing (missing the partial-match split); forgetting that a query prefix can end inside an edge label.
// Follow-ups: delete with merge (a node left with one child and no word merges into its edge); store ranges into one big buffer instead of Strings.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct RNode {
    end: bool,
    kids: Vec<(String, RNode)>, // distinct first bytes
}
impl RNode {
    fn insert(&mut self, w: &str) -> bool {
        let Some(&first) = w.as_bytes().first() else {
            return !std::mem::replace(&mut self.end, true);
        };
        let Some(i) = self.kids.iter().position(|(l, _)| l.as_bytes()[0] == first) else {
            self.kids.push((
                w.to_string(),
                RNode {
                    end: true,
                    kids: vec![],
                },
            ));
            return true;
        };
        let common = common_len(&self.kids[i].0, w);
        if common < self.kids[i].0.len() {
            // partial match: split the edge into label[..common] -> mid -> (label[common..], old child)
            let (label, child) = std::mem::take(&mut self.kids[i]);
            let mid = RNode {
                end: false,
                kids: vec![(label[common..].to_string(), child)],
            };
            self.kids[i] = (label[..common].to_string(), mid);
        }
        self.kids[i].1.insert(&w[common..])
    }
    /// The node at (or just below, if `p` ends mid-edge) the position of prefix `p`.
    fn locate(&self, p: &str) -> Option<&RNode> {
        let Some(&first) = p.as_bytes().first() else {
            return Some(self);
        };
        let (label, child) = self.kids.iter().find(|(l, _)| l.as_bytes()[0] == first)?;
        let common = common_len(label, p);
        if common == p.len() {
            Some(child) // p is a prefix of the label: everything below `child` matches
        } else if common == label.len() {
            child.locate(&p[common..])
        } else {
            None
        }
    }
    fn words(&self) -> usize {
        usize::from(self.end) + self.kids.iter().map(|(_, k)| k.words()).sum::<usize>()
    }
    fn nodes(&self) -> usize {
        1 + self.kids.iter().map(|(_, k)| k.nodes()).sum::<usize>()
    }
    fn has(&self, w: &str) -> bool {
        if w.is_empty() {
            return self.end;
        }
        self.kids
            .iter()
            .find(|(l, _)| w.starts_with(l.as_str()))
            .is_some_and(|(l, k)| k.has(&w[l.len()..]))
    }
}
#[derive(Default)]
struct Radix(RNode);
impl PrefixSet for Radix {
    fn ins(&mut self, w: &str) -> bool {
        self.0.insert(w)
    }
    fn has(&self, w: &str) -> bool {
        self.0.has(w)
    }
    fn pre(&self, p: &str) -> bool {
        self.0.locate(p).is_some()
    }
    fn cnt(&self, p: &str) -> usize {
        self.0.locate(p).map_or(0, |n| n.words())
    }
}
fn q15() {
    let mut t = Radix::default();
    for w in [
        "romane",
        "romanus",
        "romulus",
        "rubens",
        "ruber",
        "rubicon",
        "rubicundus",
    ] {
        t.ins(w);
    }
    assert_eq!(t.0.nodes(), 14); // the classic Wikipedia example: 7 words, 14 nodes (a plain trie needs one node per character)
    assert!(t.pre("rom") && t.pre("rubic") && !t.pre("rubx") && t.has("ruber") && !t.has("rube"));
    check_prefix_set::<Radix>(0x1515_1515_AAAA_0000, &|r| gen_word(r, 7, 3));
    let mut r = Rng(0x1515_DEAD_BEEF_0001);
    for _ in 0..500 {
        let (mut radix, mut plain) = (RNode::default(), ArrTrie::default());
        let mut n = 0;
        for _ in 0..30 {
            let w = gen_word(&mut r, 12, 2);
            if plain.insert(&w) {
                n += 1;
                assert!(radix.insert(&w));
            }
        }
        assert!(
            radix.nodes() <= 2 * n,
            "radix has {} nodes for {n} words",
            radix.nodes()
        );
        assert!(radix.nodes() <= plain.nodes());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. Trie vs HashSet vs sorted Vec for prefix queries: which wins and what does it cost?
// HashSet<String>: O(1) exact lookup, but a prefix query must scan everything (O(n * L)): no ordering at all.
// Sorted Vec<String>: `partition_point` finds the first match in O(log n * L); the matches are CONTIGUOUS, so count/enumerate costs O(log n + m).
// Memory is just the strings. Inserts are O(n) (shift); great for static dictionaries.
// Trie: O(|p|) prefix queries independent of n, incremental inserts, shared prefixes; but each node costs a fat child table. With
// `[Option<Box<Node>>; 26]` a node is ~224 bytes plus a heap allocation, far more than the one or two characters it represents.
// Rust wrinkle: `size_of::<Option<Box<T>>>() == size_of::<Box<T>>() == 8` (niche optimization: None is the null pointer), so the 26-slot array
// is 208 bytes. Measure instead of guessing: `size_of` for the node, node counts for the shape.
// Interviewer is testing: "it depends" backed by numbers: static vs dynamic data, memory budget, query mix, locality.
// Mistakes: assuming a trie is always smaller (it is usually bigger for random words); building a trie for exact lookups only.
// Follow-ups: compress to radix (Q15), DAWG/FST (the `fst` crate) for huge static sets, arena with sorted edge lists (Q3).
// ---------------------------------------------------------------------------------------------------------------------
fn sorted_count(v: &[String], p: &str) -> usize {
    let lo = v.partition_point(|w| w.as_str() < p);
    v[lo..].partition_point(|w| w.starts_with(p))
}
fn q16() {
    let mut r = Rng(0x1616_2222_3333_4444);
    for _ in 0..2000 {
        let set: BTreeSet<String> = (0..1 + r.range(40))
            .map(|_| gen_word(&mut r, 6, 3))
            .collect();
        let (mut t, hs) = (
            ArrTrie::default(),
            set.iter().cloned().collect::<HashSet<String>>(),
        );
        let v: Vec<String> = set.iter().cloned().collect();
        for w in &v {
            t.insert(w);
        }
        for _ in 0..10 {
            let p = {
                let q = gen_word(&mut r, 6, 3);
                rand_prefix(&mut r, &q)
            };
            let by_hash = hs.iter().filter(|w| w.starts_with(&p)).count(); // the scan a hash set forces
            assert_eq!(t.count_prefix(&p), by_hash);
            assert_eq!(sorted_count(&v, &p), by_hash);
        }
    }
    // memory: 5000 random lowercase words
    let mut r = Rng(0x1616_5555_6666_7777);
    let words: BTreeSet<String> = (0..5000).map(|_| gen_word(&mut r, 10, 26)).collect();
    let mut t = ArrTrie::default();
    let (mut chars, mut vec_bytes) = (0usize, 0usize);
    for w in &words {
        t.insert(w);
        chars += w.len();
        vec_bytes += size_of::<String>() + w.len();
    }
    let node_bytes = size_of::<ANode>();
    let trie_bytes = t.nodes() * (node_bytes + 16); // + ~16 B malloc overhead per Box
    println!(
        "    Q16: {} words, {chars} chars; trie {} nodes x {node_bytes} B = ~{} KiB; sorted Vec<String> ~{} KiB; Option<Box<_>> is {} B",
        words.len(),
        t.nodes(),
        trie_bytes / 1024,
        vec_bytes / 1024,
        size_of::<Option<Box<ANode>>>()
    );
    assert_eq!(size_of::<Option<Box<ANode>>>(), size_of::<usize>());
    assert!(t.nodes() <= chars + 1);
    assert!(
        trie_bytes > 5 * vec_bytes,
        "random words share few prefixes: the trie is the memory hog"
    );
}

fn main() {
    q15();
    println!("Q15: ok");
    q16();
    println!("Q16: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix_splits_an_edge_and_keeps_both_words() {
        let mut r = Radix::default();
        assert!(r.ins("romane"));
        assert!(r.ins("romanus"));
        assert!(r.ins("roman"));
        assert!(r.has("roman") && r.has("romane") && !r.has("rom"));
        assert!(r.pre("rom"));
        assert_eq!(r.cnt("roma"), 3);
    }
}
