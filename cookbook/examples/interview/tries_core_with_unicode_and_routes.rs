//! RECIPE 4749 (interview): trie interview questions in Rust: walk bytes or chars for Unicode words, and longest-prefix match for IPv4-style routes with a binary trie.
//! LEVEL: intermediate
//! Use in: trie follow-ups about text encoding, and IP routing tables with longest-prefix match.   Run: cargo run --release --example tries_core_with_unicode_and_routes
//! COMMON USES: tries over UTF-8 text, normalisation and case-folding pitfalls, IP routing tables, longest-prefix lookups.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ , https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the char trie this file borrows)
//! Part 6 of 6 of the core trie questions. Before: tries_core_variants_and_tradeoffs.rs (Q15-Q16).
//!
//! QUESTION BANK
//! Q17. Unicode: should the trie walk bytes or chars? What breaks with normalization and case folding? [Medium] [asked: common]
//! Q18. Longest-prefix match for IPv4-style routing with a binary trie. [Medium] [asked: common]

use std::collections::{BTreeMap, BTreeSet, HashMap};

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
// Borrowed from Q2 (tries_core_questions.rs), where it is explained: `MapTrie`.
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

// ---------------------------------------------------------------------------------------------------------------------
// Q17. Unicode: bytes or chars?
// Facts: Rust `str` is UTF-8. A trie over BYTES is correct for any valid `&str` (a valid prefix always ends on a char boundary, and UTF-8
// byte order equals code-point order), with a 256-way or small-map child table, but each non-ASCII char costs 2 to 4 nodes. A trie over
// `char` (Unicode scalar values) is shorter and simpler but needs a map child table (1.1M possible values). Neither handles NORMALIZATION
// ("é" as U+00E9 vs "e" + U+0301 are different strings) or CASE FOLDING ("İ".to_lowercase() is two chars); users see GRAPHEMES. Normalize
// (NFC) and fold at the boundary before inserting and before querying (needs the `unicode-normalization` crate; std alone cannot).
// Rust wrinkle: `&s[..n]` panics off a char boundary; slicing by byte index is only safe where `is_char_boundary(n)`. Iterate `chars()`
// or `char_indices()` rather than `0..s.len()` when words may be non-ASCII. `s.len()` is bytes, `s.chars().count()` is scalars.
// Interviewer is testing: knowing `len()` is not the character count, and choosing the key unit deliberately.
// Mistakes: indexing `s.chars().nth(i)` in a loop (O(n^2)); `as u8` on a char; assuming one char equals one user-visible character.
// Follow-ups: grapheme clusters (unicode-segmentation); collation-aware sorting (ICU); byte trie for arbitrary binary keys.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default)]
struct ByteTrie {
    kids: BTreeMap<u8, ByteTrie>,
    end: bool,
    pass: usize,
}
impl ByteTrie {
    fn find(&self, w: &str) -> Option<&ByteTrie> {
        let mut cur = self;
        for b in w.bytes() {
            cur = cur.kids.get(&b)?;
        }
        Some(cur)
    }
    fn nodes(&self) -> usize {
        1 + self.kids.values().map(|k| k.nodes()).sum::<usize>()
    }
}
impl PrefixSet for ByteTrie {
    fn ins(&mut self, w: &str) -> bool {
        if self.has(w) {
            return false;
        }
        let mut cur = &mut *self;
        cur.pass += 1;
        for b in w.bytes() {
            cur = cur.kids.entry(b).or_default();
            cur.pass += 1;
        }
        cur.end = true;
        true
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
fn q17() {
    let alpha = ['a', 'é', 'ß', '日', '🦀'];
    let mk = |r: &mut Rng| -> String {
        (0..1 + r.range(4))
            .map(|_| alpha[r.range(alpha.len())])
            .collect()
    };
    check_prefix_set::<ByteTrie>(0x1717_0000_AAAA_0001, &mk);
    check_prefix_set::<MapTrie>(0x1717_0000_AAAA_0001, &mk); // same seed: both agree with the oracle on the same inputs
    let (mut bt, mut ct) = (ByteTrie::default(), MapTrie::default());
    for w in ["日本", "日本語", "🦀", "é"] {
        bt.ins(w);
        ct.insert(w);
    }
    assert!(
        bt.nodes() > ct.nodes(),
        "byte trie spends 3 nodes per CJK char, 4 per emoji"
    );
    println!(
        "    Q17: nodes for 日本/日本語/🦀/é: byte trie {}, char trie {}",
        bt.nodes(),
        ct.nodes()
    );
    assert_eq!("日本語".len(), 9);
    assert_eq!("日本語".chars().count(), 3);
    assert!(!"日本語".is_char_boundary(1) && "日本語".is_char_boundary(3));
    // normalization: two spellings of "é" are different keys; case folding changes length
    let (nfc, nfd) = ("\u{e9}", "e\u{301}");
    assert_ne!(nfc, nfd);
    assert!(bt.has(nfc) && !bt.has(nfd));
    assert_eq!("İ".to_lowercase().chars().count(), 2);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q18. Longest-prefix match (IPv4-style routing) with a binary trie.
// Approach: one level per BIT. Insert (prefix, len, next hop) walks `len` bits from the most significant end and stores the hop at that node.
// Lookup walks all 32 bits of the address, remembering the last hop seen: the deepest stored prefix on the path is the longest match.
// O(32) per op regardless of table size. Production routers use multibit/stride tries or Patricia tries to cut memory accesses.
// Rust wrinkle: arena `Vec<Node>` with `[u32; 2]` children (0 = none) again; mask the prefix with a `checked_shl`-safe expression because
// `!0u32 << 32` is an overflow (panic in debug): handle len == 0 explicitly.
// Interviewer is testing: reading bits MSB-first, "remember the last match" while descending, the /0 default route and overwrite semantics.
// Mistakes: stopping at the first match (shortest prefix); shifting by 32; not masking host bits of the stored prefix.
// Follow-ups: delete a route; IPv6 (128-bit, use u128); compress with path compression (Q15); concurrent readers with RCU/arc-swap.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default, Clone, Copy)]
struct LNode {
    kids: [u32; 2],
    hop: Option<u32>,
}
struct Lpm {
    nodes: Vec<LNode>,
}
fn mask(prefix: u32, len: u8) -> u32 {
    if len == 0 {
        0
    } else {
        prefix & (!0u32 << (32 - len as u32))
    }
}
impl Lpm {
    fn new() -> Self {
        Lpm {
            nodes: vec![LNode::default()],
        }
    }
    fn insert(&mut self, prefix: u32, len: u8, hop: u32) {
        let mut cur = 0usize;
        for i in 0..len as u32 {
            let bit = ((prefix >> (31 - i)) & 1) as usize;
            if self.nodes[cur].kids[bit] == 0 {
                self.nodes.push(LNode::default());
                let id = (self.nodes.len() - 1) as u32;
                self.nodes[cur].kids[bit] = id;
            }
            cur = self.nodes[cur].kids[bit] as usize;
        }
        self.nodes[cur].hop = Some(hop);
    }
    fn lookup(&self, addr: u32) -> Option<u32> {
        let (mut cur, mut best) = (0usize, self.nodes[0].hop);
        for i in 0..32 {
            match self.nodes[cur].kids[((addr >> (31 - i)) & 1) as usize] {
                0 => break,
                n => cur = n as usize,
            }
            best = self.nodes[cur].hop.or(best);
        }
        best
    }
}
fn q18() {
    let mut t = Lpm::new();
    t.insert(0, 0, 1); // default route
    t.insert(0x0A00_0000, 8, 2); // 10.0.0.0/8
    t.insert(0x0A01_0000, 16, 3); // 10.1.0.0/16
    assert_eq!(t.lookup(0x0A01_0203), Some(3));
    assert_eq!(t.lookup(0x0A02_0203), Some(2));
    assert_eq!(t.lookup(0xC0A8_0001), Some(1));
    assert_eq!(Lpm::new().lookup(5), None);
    let mut r = Rng(0x1818_1818_7777_9999);
    let gen_addr = |r: &mut Rng| {
        ((r.range(8) as u32) << 29) | ((r.range(8) as u32) << 26) | (r.next() as u32 & 0x03FF_FFFF)
    };
    for _ in 0..2000 {
        let (mut t, mut table) = (Lpm::new(), BTreeMap::<(u32, u8), u32>::new());
        for _ in 0..1 + r.range(10) {
            let (len, p) = (r.range(7) as u8, gen_addr(&mut r));
            let hop = r.range(100) as u32;
            t.insert(p, len, hop);
            table.insert((mask(p, len), len), hop);
        }
        for _ in 0..20 {
            let a = gen_addr(&mut r);
            let want = table
                .iter()
                .filter(|((p, l), _)| mask(a, *l) == *p)
                .max_by_key(|((_, l), _)| *l)
                .map(|(_, &h)| h);
            assert_eq!(t.lookup(a), want, "addr {a:#x}");
        }
    }
}

fn main() {
    q17();
    println!("Q17: ok");
    q18();
    println!("Q18: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_matching_prefix_wins() {
        let ip = |a: u32, b: u32, c: u32, d: u32| (a << 24) | (b << 16) | (c << 8) | d;
        let mut t = Lpm::new();
        t.insert(ip(10, 0, 0, 0), 8, 1);
        t.insert(ip(10, 1, 0, 0), 16, 2);
        assert_eq!(t.lookup(ip(10, 1, 2, 3)), Some(2));
        assert_eq!(t.lookup(ip(10, 9, 9, 9)), Some(1));
        assert_eq!(t.lookup(ip(11, 0, 0, 0)), None);
    }

    #[test]
    fn byte_trie_finds_multi_byte_words() {
        let mut t = ByteTrie::default();
        assert!(t.ins("日本"));
        assert!(t.has("日本") && !t.has("日"));
        assert!(t.pre("日"));
    }
}
