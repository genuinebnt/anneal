//! RECIPE 4754 (interview): trie interview question in Rust: put an LRU cache of prefix results in front of a trie, and keep it correct when words are added.
//! LEVEL: advanced
//! Use in: system-design follow-ups to autocomplete: caching hot prefixes, cache invalidation on writes.   Run: cargo run --release --example tries_consistent_with_a_cache
//! COMMON USES: LRU caches, read-through caching of query results, invalidating every key a write can change.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 6 of 6 of the advanced trie questions. Before: tries_combining_words.rs (Q12-Q14).
//!
//! QUESTION BANK
//! Q15. Put an LRU cache of prefix results in front of a trie, and invalidate it correctly on insert. [Medium] [asked: common]

use std::collections::{BTreeMap, BTreeSet, HashMap};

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

// ---------------------------------------------------------------------------------------------------------------------
// Q15. Put an LRU cache of prefix results in front of a trie, and invalidate it correctly.
// Approach: hot prefixes ("a", "th", "app") dominate autocomplete traffic, so cache `prefix -> top-3 words`. Evict the least recently used
// when full. Correctness rule people forget: INSERTING a word changes the answer for EVERY prefix of that word, so those cache entries must be
// removed (|word| + 1 lookups; or version-stamp the cache). LRU here = `HashMap<key, (value, tick)>` + `BTreeMap<tick, key>`: O(log n) per op
// and 100 percent safe Rust (the classic O(1) version is a hash map plus a doubly linked list: see linked_lists_with_back_pointers.rs Q20/Q21).
// Rust wrinkle: updating the recency order needs `&mut self` over two fields at once (`map` and `order`): direct field access in one method
// satisfies the borrow checker, a helper taking `&mut self.map` plus `&mut self.order` also works. `BTreeMap::pop_first` gives the oldest tick.
// Interviewer is testing: cache invalidation (the second hard problem), the eviction data structure, hit/miss accounting, capacity edge cases.
// Mistakes: caching but never invalidating (stale suggestions); invalidating only the exact word; leaking `order` entries when a key is re-put.
// Follow-ups: TTLs; caching misses (negative caching); sharded/concurrent caches (per-shard Mutex); write-through vs write-around.
// ---------------------------------------------------------------------------------------------------------------------
struct Lru<V: Clone> {
    cap: usize,
    tick: u64,
    map: HashMap<String, (V, u64)>,
    order: BTreeMap<u64, String>,
    hits: u64,
    misses: u64,
}
impl<V: Clone> Lru<V> {
    fn new(cap: usize) -> Self {
        Lru {
            cap,
            tick: 0,
            map: HashMap::new(),
            order: BTreeMap::new(),
            hits: 0,
            misses: 0,
        }
    }
    fn get(&mut self, k: &str) -> Option<V> {
        match self.map.get_mut(k) {
            Some((v, t)) => {
                self.order.remove(t);
                self.tick += 1;
                *t = self.tick;
                self.order.insert(self.tick, k.to_string());
                self.hits += 1;
                Some(v.clone())
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }
    fn put(&mut self, k: &str, v: V) {
        if self.cap == 0 {
            return;
        }
        if let Some((_, t)) = self.map.remove(k) {
            self.order.remove(&t);
        } else if self.map.len() == self.cap
            && let Some((_, oldest)) = self.order.pop_first()
        {
            self.map.remove(&oldest);
        }
        self.tick += 1;
        self.order.insert(self.tick, k.to_string());
        self.map.insert(k.to_string(), (v, self.tick));
    }
    fn invalidate(&mut self, k: &str) {
        if let Some((_, t)) = self.map.remove(k) {
            self.order.remove(&t);
        }
    }
}
#[derive(Default)]
struct DictTrie {
    kids: BTreeMap<char, DictTrie>,
    end: bool,
}
impl DictTrie {
    fn insert(&mut self, w: &str) {
        let mut cur = &mut *self;
        for c in w.chars() {
            cur = cur.kids.entry(c).or_default();
        }
        cur.end = true;
    }
    /// The 3 lexicographically smallest words with this prefix (BTreeMap order makes the first 3 found the smallest).
    fn top3(&self, p: &str) -> Vec<String> {
        fn go(n: &DictTrie, path: &mut String, out: &mut Vec<String>) {
            if out.len() == 3 {
                return;
            }
            if n.end {
                out.push(path.clone());
            }
            for (&c, k) in &n.kids {
                path.push(c);
                go(k, path, out);
                path.pop();
            }
        }
        let mut cur = self;
        for c in p.chars() {
            match cur.kids.get(&c) {
                Some(n) => cur = n,
                None => return vec![],
            }
        }
        let mut out = Vec::new();
        go(cur, &mut p.to_string(), &mut out);
        out
    }
}
struct CachedAutocomplete {
    trie: DictTrie,
    cache: Lru<Vec<String>>,
}
impl CachedAutocomplete {
    fn insert(&mut self, w: &str) {
        self.trie.insert(w);
        for k in 0..=w.len() {
            self.cache.invalidate(&w[..k]); // every prefix of w (including "") may now have a different top 3
        }
    }
    fn suggest(&mut self, p: &str) -> Vec<String> {
        if let Some(v) = self.cache.get(p) {
            return v;
        }
        let v = self.trie.top3(p);
        self.cache.put(p, v.clone());
        v
    }
}
fn q15() {
    let mut l: Lru<i32> = Lru::new(2);
    l.put("a", 1);
    l.put("b", 2);
    assert_eq!(l.get("a"), Some(1)); // a is now most recent
    l.put("c", 3); // evicts b
    assert_eq!(l.get("b"), None);
    assert_eq!((l.get("a"), l.get("c")), (Some(1), Some(3)));
    l.put("a", 10); // re-put must not leak an order entry
    assert_eq!(l.order.len(), l.map.len());
    let mut r = Rng(0x1515_CAFE_0000_1515);
    let mut total_hits = 0;
    for _ in 0..2000 {
        let cap = r.range(5);
        let mut ca = CachedAutocomplete {
            trie: DictTrie::default(),
            cache: Lru::new(cap),
        };
        let mut dict = BTreeSet::<String>::new();
        let mut queries = 0u64;
        for _ in 0..40 {
            if r.range(3) == 0 {
                let w = gen_word(&mut r, 4, 3);
                ca.insert(&w);
                dict.insert(w);
            } else {
                let mut p = gen_word(&mut r, 3, 3);
                if r.range(6) == 0 {
                    p.clear();
                }
                queries += 1;
                let want: Vec<String> = dict
                    .iter()
                    .filter(|w| w.starts_with(p.as_str()))
                    .take(3)
                    .cloned()
                    .collect();
                assert_eq!(ca.suggest(&p), want, "prefix {p:?}");
            }
            assert!(ca.cache.map.len() <= cap && ca.cache.order.len() == ca.cache.map.len());
        }
        assert_eq!(ca.cache.hits + ca.cache.misses, queries);
        total_hits += ca.cache.hits;
    }
    assert!(total_hits > 0, "the cache must actually be used");
    println!("    Q15: cache hits across the random runs: {total_hits}");
}

fn main() {
    q15();
    println!("Q15: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_the_least_recently_used_key() {
        let mut c = Lru::new(2);
        c.put("a", 1);
        c.put("b", 2);
        assert_eq!(c.get("a"), Some(1)); // "b" is now the oldest
        c.put("c", 3);
        assert_eq!(c.get("b"), None);
        assert_eq!((c.get("a"), c.get("c")), (Some(1), Some(3)));
    }
}
