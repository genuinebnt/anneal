//! RECIPE 5252 (interview): "implement it yourself" Rust questions: `MyHashMap<K, V>` with separate chaining, resizing and `&str` lookups, and a `MyString` that keeps its UTF-8 invariant.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_hashmap_and_string
//! COMMON USES: hash tables, the `Borrow` trait for lookups, string buffers, safe wrappers over an unsafe invariant.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 4 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_stacks_and_queues.rs (Q4-Q5). Next: implement_std_from_scratch_iterators_and_option.rs (Q8-Q9).
//!
//! QUESTION BANK
//! Q6. Implement `MyHashMap<K, V>` with separate chaining and resizing, looking up `String` keys by `&str`. [Hard] [asked: very common]
//! Q7. Implement `MyString`: UTF-8 invariant, push/pop of chars, and a safe `Deref<Target = str>`. [Medium] [asked: common]

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::mem;
use std::ops::Deref;
use std::rc::Rc;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift and a drop-counting element type.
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
/// Element whose Drop appends its id to a shared log: a leak shows up as a missing id, a double drop as a duplicate.
struct D {
    id: u32,
    log: Rc<RefCell<Vec<u32>>>,
}
impl Drop for D {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.id);
    }
}
fn assert_each_dropped_once(log: &RefCell<Vec<u32>>, created: u32) {
    let mut l = log.borrow().clone();
    l.sort_unstable();
    assert_eq!(
        l,
        (0..created).collect::<Vec<_>>(),
        "every created element must be dropped exactly once"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Q6. Implement `MyHashMap<K, V>` with separate chaining and resizing.
// `buckets: Vec<Vec<(K, V)>>`; the bucket is `hash(key) % buckets.len()`; operations scan that (short) chain. Keep the load factor len/buckets at
// most 3/4: when an insert would exceed it, DOUBLE the bucket count and rehash by MOVING every entry into its new bucket (no clones). Average
// O(1) per op, amortized for the resize; worst case O(n) if every key collides (hash flooding, which is why std seeds SipHash randomly).
// Rust wrinkle: lookups take `&Q` where `K: std::borrow::Borrow<Q>` and `Q: Hash + Eq + ?Sized`, so a `MyHashMap<String, V>` is queried with a plain `&str`
// (this is exactly std's signature; `Borrow` promises K and Q hash and compare identically). `DefaultHasher::new()` is deterministic, keeping this
// recipe reproducible. `Vec::swap_remove` deletes from a chain in O(1) without shifting.
// Interviewer is testing: resize policy, `Borrow` for ergonomic lookups, ownership during rehash, what `insert` returns (the replaced value).
// Mistakes: resizing without rehashing; using `hash % cap` with the OLD cap after growth; leaking entries by `clear()` then reinserting clones;
// requiring `K: Clone`; returning `&V` that outlives a resize (the borrow checker prevents it, which is the point).
// Follow-ups: open addressing / Robin Hood / swiss tables; `entry` API; iteration order; shrinking; a custom `BuildHasher`.
// ---------------------------------------------------------------------------------------------------------------------
struct MyHashMap<K, V> {
    buckets: Vec<Vec<(K, V)>>,
    len: usize,
}
fn hash_of<Q: Hash + ?Sized>(q: &Q) -> u64 {
    let mut h = DefaultHasher::new();
    q.hash(&mut h);
    h.finish()
}
impl<K: Hash + Eq, V> MyHashMap<K, V> {
    fn new() -> Self {
        MyHashMap {
            buckets: (0..4).map(|_| Vec::new()).collect(),
            len: 0,
        }
    }
    fn len(&self) -> usize {
        self.len
    }
    fn bucket_of<Q: Hash + ?Sized>(&self, q: &Q) -> usize {
        (hash_of(q) % self.buckets.len() as u64) as usize
    }
    fn resize(&mut self) {
        let new_n = self.buckets.len() * 2;
        let old = mem::replace(&mut self.buckets, (0..new_n).map(|_| Vec::new()).collect());
        for (k, v) in old.into_iter().flatten() {
            let b = (hash_of(&k) % new_n as u64) as usize;
            self.buckets[b].push((k, v)); // moved, never cloned
        }
    }
    fn insert(&mut self, k: K, v: V) -> Option<V> {
        let b = self.bucket_of(&k);
        if let Some(slot) = self.buckets[b].iter_mut().find(|(ek, _)| *ek == k) {
            return Some(mem::replace(&mut slot.1, v));
        }
        if (self.len + 1) * 4 > self.buckets.len() * 3 {
            self.resize();
        }
        let b = self.bucket_of(&k); // recompute: the bucket count may have changed
        self.buckets[b].push((k, v));
        self.len += 1;
        None
    }
    fn get<Q>(&self, q: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.buckets[self.bucket_of(q)]
            .iter()
            .find(|(k, _)| std::borrow::Borrow::<Q>::borrow(k) == q)
            .map(|(_, v)| v)
    }
    fn get_mut<Q>(&mut self, q: &Q) -> Option<&mut V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let b = self.bucket_of(q);
        self.buckets[b]
            .iter_mut()
            .find(|(k, _)| std::borrow::Borrow::<Q>::borrow(k) == q)
            .map(|(_, v)| v)
    }
    fn contains_key<Q>(&self, q: &Q) -> bool
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get(q).is_some()
    }
    fn remove<Q>(&mut self, q: &Q) -> Option<V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let b = self.bucket_of(q);
        let i = self.buckets[b]
            .iter()
            .position(|(k, _)| std::borrow::Borrow::<Q>::borrow(k) == q)?;
        self.len -= 1;
        Some(self.buckets[b].swap_remove(i).1)
    }
    fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.buckets.iter().flatten().map(|(k, v)| (k, v))
    }
    fn longest_chain(&self) -> usize {
        self.buckets.iter().map(|b| b.len()).max().unwrap_or(0)
    }
}
fn q6() {
    let mut m: MyHashMap<String, i32> = MyHashMap::new();
    assert_eq!(m.insert("one".into(), 1), None);
    assert_eq!(m.insert("one".into(), 11), Some(1));
    assert_eq!(m.get("one"), Some(&11)); // &str lookup in a String-keyed map via Borrow
    *m.get_mut("one").unwrap() += 1;
    assert_eq!(
        (m.remove("one"), m.remove("one"), m.len()),
        (Some(12), None, 0)
    );

    // 30k random ops vs std HashMap, values are drop-counted
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut next_id = 0u32;
    let (mut mine, mut oracle): (MyHashMap<u32, D>, HashMap<u32, u32>) =
        (MyHashMap::new(), HashMap::new());
    let mut r = Rng(0x0606_6060_0606_6060);
    for _ in 0..30_000 {
        let k = r.range(400) as u32;
        match r.range(5) {
            0 | 1 => {
                let d = D {
                    id: next_id,
                    log: log.clone(),
                };
                next_id += 1;
                let id = d.id;
                assert_eq!(mine.insert(k, d).map(|d| d.id), oracle.insert(k, id));
            }
            2 => assert_eq!(mine.remove(&k).map(|d| d.id), oracle.remove(&k)),
            3 => assert_eq!(mine.get(&k).map(|d| d.id), oracle.get(&k).copied()),
            _ => assert_eq!(mine.contains_key(&k), oracle.contains_key(&k)),
        }
        assert_eq!(mine.len(), oracle.len());
        assert!(
            mine.len() * 4 <= mine.buckets.len() * 3,
            "load factor stays <= 3/4"
        );
    }
    let mut a: Vec<(u32, u32)> = mine.iter().map(|(k, d)| (*k, d.id)).collect();
    let mut b: Vec<(u32, u32)> = oracle.iter().map(|(k, v)| (*k, *v)).collect();
    a.sort();
    b.sort();
    assert_eq!(a, b);
    println!(
        "    Q6: {} entries in {} buckets, longest chain {}",
        mine.len(),
        mine.buckets.len(),
        mine.longest_chain()
    );
    drop(mine);
    assert_each_dropped_once(&log, next_id);
    // string keys looked up by &str
    let mut sm: MyHashMap<String, usize> = MyHashMap::new();
    let mut so: HashMap<String, usize> = HashMap::new();
    for i in 0..5000usize {
        let key = format!("k{}", r.range(300));
        assert_eq!(sm.insert(key.clone(), i), so.insert(key, i));
        let probe = format!("k{}", r.range(300));
        assert_eq!(sm.get(probe.as_str()), so.get(probe.as_str()));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. Implement `MyString`.
// A `Vec<u8>` plus ONE invariant: the bytes are always valid UTF-8. Every mutator must preserve it: `push(char)` appends `char::encode_utf8`;
// `push_str` appends a `&str`'s bytes (valid by type); `pop` removes a whole last char (`len_utf8`); `truncate` asserts a char boundary. With the
// invariant, `as_str` can skip validation via `from_utf8_unchecked`, and `Deref<Target = str>` gives every `str` method. Constructing from raw
// bytes (`from_utf8`) VALIDATES, which is the only way untrusted bytes enter.
// Rust wrinkle: `unsafe` is justified by an invariant the type enforces privately (private field!). Making `buf` public would let any caller break it.
// `len()` is bytes, not chars; slicing at a non-boundary panics.
// Interviewer is testing: invariant-based unsafe, UTF-8 encoding facts (1-4 bytes), `is_char_boundary`, why `s[i]` indexing is not provided.
// Mistakes: popping one byte; `push` of `c as u8`; exposing `&mut Vec<u8>`; unchecked construction from user bytes.
// Follow-ups: `insert`/`remove` at a char boundary; small-string optimization; `Cow<str>`; `String::from_utf8_lossy`.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Default, Clone)]
struct MyString {
    buf: Vec<u8>, // invariant: always valid UTF-8 (the field is private to this module's API)
}
impl MyString {
    fn new() -> Self {
        MyString { buf: Vec::new() }
    }
    fn from_utf8(bytes: Vec<u8>) -> Result<Self, std::str::Utf8Error> {
        std::str::from_utf8(&bytes)?; // validate untrusted bytes
        Ok(MyString { buf: bytes })
    }
    fn as_str(&self) -> &str {
        // SAFETY: `buf` is only ever extended with whole `&str`/`char` encodings, shortened at char boundaries, or built from validated bytes,
        // so it is always valid UTF-8.
        unsafe { std::str::from_utf8_unchecked(&self.buf) }
    }
    fn push_str(&mut self, s: &str) {
        self.buf.extend_from_slice(s.as_bytes());
    }
    fn push(&mut self, c: char) {
        let mut tmp = [0u8; 4];
        self.buf
            .extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
    }
    fn pop(&mut self) -> Option<char> {
        let c = self.as_str().chars().next_back()?;
        self.buf.truncate(self.buf.len() - c.len_utf8());
        Some(c)
    }
    fn truncate(&mut self, n: usize) {
        if n <= self.buf.len() {
            assert!(
                self.as_str().is_char_boundary(n),
                "truncate must land on a char boundary"
            );
            self.buf.truncate(n);
        }
    }
}
impl Deref for MyString {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl fmt::Display for MyString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}
impl From<&str> for MyString {
    fn from(s: &str) -> Self {
        MyString {
            buf: s.as_bytes().to_vec(),
        }
    }
}
fn q7() {
    let mut s = MyString::from("héllo");
    assert_eq!((s.len(), s.chars().count()), (6, 5));
    s.push('🦀');
    s.push_str("日本");
    assert_eq!(s.to_uppercase(), "HÉLLO🦀日本"); // any str method through Deref
    assert_eq!(
        (s.pop(), s.pop(), s.pop()),
        (Some('本'), Some('日'), Some('🦀'))
    );
    assert_eq!(format!("[{:>8}]", s), "[   héllo]");
    assert!(MyString::from_utf8(vec![0xff, 0xfe]).is_err());
    assert_eq!(
        MyString::from_utf8("ok".as_bytes().to_vec())
            .unwrap()
            .as_str(),
        "ok"
    );
    let alpha = ['a', 'é', 'ß', '日', '🦀', ' '];
    let mut r = Rng(0x0707_7070_0707_7070);
    for _ in 0..2000 {
        let (mut mine, mut std_s) = (MyString::new(), String::new());
        for _ in 0..30 {
            match r.range(4) {
                0 => {
                    let c = alpha[r.range(alpha.len())];
                    mine.push(c);
                    std_s.push(c);
                }
                1 => {
                    let t: String = (0..r.range(4))
                        .map(|_| alpha[r.range(alpha.len())])
                        .collect();
                    mine.push_str(&t);
                    std_s.push_str(&t);
                }
                2 => assert_eq!(mine.pop(), std_s.pop()),
                _ => {
                    let boundaries: Vec<usize> = (0..=std_s.len())
                        .filter(|&i| std_s.is_char_boundary(i))
                        .collect();
                    let n = boundaries[r.range(boundaries.len())];
                    mine.truncate(n);
                    std_s.truncate(n);
                }
            }
            assert_eq!(mine.as_str(), std_s);
            assert!(std::str::from_utf8(&mine.buf).is_ok());
        }
    }
}

fn main() {
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_returns_the_old_value_and_string_keys_are_found_by_str() {
        let mut m: MyHashMap<String, i32> = MyHashMap::new();
        assert_eq!(m.insert("a".to_string(), 1), None);
        assert_eq!(m.insert("a".to_string(), 2), Some(1));
        assert_eq!(m.get("a"), Some(&2)); // &str, no String allocated for the lookup
        assert!(!m.contains_key("b"));
        assert_eq!((m.remove("a"), m.len()), (Some(2), 0));
    }

    #[test]
    fn mystring_pops_whole_chars_and_rejects_bad_utf8() {
        let mut s = MyString::from("a");
        s.push('é');
        s.push_str("€");
        assert_eq!((s.len(), s.pop(), s.pop()), (6, Some('€'), Some('é')));
        assert_eq!(s.as_str(), "a");
        assert!(MyString::from_utf8(vec![0xff, 0xfe]).is_err());
    }

    #[test]
    #[should_panic(expected = "char boundary")]
    fn truncate_inside_a_char_panics() {
        let mut s = MyString::from("é"); // two bytes
        s.truncate(1);
    }
}
