//! RECIPE 6450 (language): implementing the std traits, part 2: keys and ordering (`Eq`/`Hash`/`Borrow`/`AsRef`, `Ord` and floats)
//! LEVEL: intermediate
//! Use in: map and set keys, newtypes, sorted data, anything you put in a `HashMap` or `BTreeMap` or sort.   Run: cargo run --release --example implementing_std_traits_keys_and_ordering
#![allow(dead_code)]
//!
//! WHAT: part 2 of the std traits tour (part 1 is `implementing_std_traits.rs`). Keys: a case-insensitive key whose
//! `Eq` and `Hash` agree, a broken one whose `Hash` disagrees with `Eq` (a map then loses equal keys), and `Borrow`
//! and `AsRef` for cheap lookups and views. Ordering: why `f64` is not `Ord`, and a total-order wrapper that sorts NaN
//! and -0 the same way every time.
//! WHY: `HashMap`, `HashSet`, `BTreeMap`, `sort` and `binary_search` trust these laws. Break one and you get wrong
//! answers, not compile errors.
//! HOW: every section prints a line and asserts the law, including seeded random tests (xorshift, no deps).
//!
//! COMMON USES: case-insensitive map keys (HTTP headers, identifiers), looking up `String` keys with a `&str`,
//! sorting floats and using them as keys.
//!
//! Read: std::borrow::Borrow https://doc.rust-lang.org/std/borrow/trait.Borrow.html (the Hash/Eq contract)
use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasherDefault, Hash, Hasher};

/// Tiny seeded xorshift64 generator so the random tests are reproducible without dependencies.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 3. Hash / Eq consistency, Borrow, AsRef
// ---------------------------------------------------------------------------------------------------------------

type FixedState = BuildHasherDefault<DefaultHasher>; // deterministic hasher so the "bug" demo cannot flake

/// Case-insensitive key done right: Eq and Hash both ignore ASCII case.
#[derive(Debug, Clone)]
struct Ci(String);
impl PartialEq for Ci {
    fn eq(&self, o: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&o.0)
    }
}
impl Eq for Ci {}
impl Hash for Ci {
    fn hash<H: Hasher>(&self, h: &mut H) {
        // The law: a == b  =>  hash(a) == hash(b). Hash the *normalised* bytes, mirroring `str`'s 0xff terminator
        // so ("ab","c") and ("a","bc") style sequences still differ.
        for b in self.0.bytes() {
            h.write_u8(b.to_ascii_lowercase());
        }
        h.write_u8(0xff);
    }
}

/// BROKEN on purpose: Eq ignores case but Hash looks at the raw bytes. Equal keys land in different buckets.
#[derive(Debug, Clone)]
struct BadCi(String);
impl PartialEq for BadCi {
    fn eq(&self, o: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&o.0)
    }
}
impl Eq for BadCi {}
impl Hash for BadCi {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.hash(h); // BUG: "Key" == "KEY" but their hashes differ
    }
}

/// An owned name whose Hash/Eq are exactly `str`'s (derive does that for a one-field newtype over String), so it
/// may implement `Borrow<str>` and `HashMap<Name, V>::get("literal")` works without allocating a Name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Name(String);
impl std::borrow::Borrow<str> for Name {
    // Borrow's contract: Eq, Ord and Hash of the borrowed form MUST match the owned form. If you cannot promise
    // that (e.g. Ci vs str), do not implement Borrow<str>; AsRef<str> carries no such promise.
    fn borrow(&self) -> &str {
        &self.0
    }
}
impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
/// Accept anything string-like without forcing callers to convert: the reason AsRef exists.
fn shout(s: impl AsRef<str>) -> String {
    s.as_ref().to_uppercase()
}

fn hash_of<T: Hash>(t: &T) -> u64 {
    let mut h = DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn hash_demo() {
    let mut rng = Rng(42);
    // random check of the law for the good type: eq => same hash
    for _ in 0..2000 {
        let base: String = (0..rng.below(12))
            .map(|_| (b'a' + rng.below(26) as u8) as char)
            .collect();
        let flipped: String = base
            .chars()
            .map(|c| {
                if rng.below(2) == 0 {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect();
        let (a, b) = (Ci(base), Ci(flipped));
        assert_eq!(a, b);
        assert_eq!(hash_of(&a), hash_of(&b));
    }
    let words: Vec<String> = (0..100).map(|i| format!("Key{i}")).collect();
    let mut good: HashMap<Ci, usize, FixedState> = HashMap::default();
    let mut bad: HashMap<BadCi, usize, FixedState> = HashMap::default();
    for (i, w) in words.iter().enumerate() {
        good.insert(Ci(w.clone()), i);
        bad.insert(BadCi(w.clone()), i);
    }
    let found_good = words
        .iter()
        .filter(|w| good.contains_key(&Ci(w.to_uppercase())))
        .count();
    let found_bad = words
        .iter()
        .filter(|w| bad.contains_key(&BadCi(w.to_uppercase())))
        .count();
    assert_eq!(
        found_good, 100,
        "consistent Hash/Eq: every upper-case lookup succeeds"
    );
    assert!(
        found_bad < 100,
        "inconsistent Hash/Eq: lookups of equal keys fail (found {found_bad}/100)"
    );
    // and the BadCi map even holds "duplicates" of equal keys
    bad.insert(BadCi("KEY1".into()), 999);
    assert!(bad.len() > 100 || bad.get(&BadCi("KEY1".into())).is_some());

    let mut names: HashMap<Name, u32> = HashMap::new();
    names.insert(Name("alice".into()), 1);
    assert_eq!(
        names.get("alice"),
        Some(&1),
        "Borrow<str> lets &str query a map keyed by Name"
    );
    assert_eq!(shout("abc"), "ABC");
    assert_eq!(shout(String::from("x")), "X");
    assert_eq!(shout(Name("n".into())), "N");
    println!(
        "3. hash/eq: good map found {found_good}/100, broken map found only {found_bad}/100 equal keys"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// 4. Ordering: why f64 is not Ord, and a total-order wrapper
// ---------------------------------------------------------------------------------------------------------------

/// `f64` is only `PartialOrd` because NaN breaks reflexivity (`NaN != NaN`) and comparability. `[1.0].sort()` does not
/// compile for that reason. This wrapper uses IEEE 754 totalOrder (`total_cmp`): -NaN < -inf < ... < -0 < +0 < ... < inf < +NaN.
#[derive(Debug, Clone, Copy)]
struct Total(f64);
impl PartialEq for Total {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal // derive Eq from Ord so the two can never disagree
    }
}
impl Eq for Total {}
impl PartialOrd for Total {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o)) // the standard pattern: PartialOrd delegates to Ord
    }
}
impl Ord for Total {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}
impl Hash for Total {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.to_bits().hash(h); // total_cmp equal <=> identical bits, so hashing bits is consistent
    }
}

fn ordering_demo() {
    assert_eq!(f64::NAN.partial_cmp(&1.0), None);
    let nan = std::hint::black_box(f64::NAN);
    assert!(nan != nan, "not reflexive, hence not Eq");
    let mut rng = Rng(7);
    // random bit patterns hit NaNs (with payloads), infinities, subnormals and both zeros
    let mut v: Vec<Total> = (0..2000)
        .map(|_| Total(f64::from_bits(rng.next())))
        .collect();
    v.extend([
        Total(0.0),
        Total(-0.0),
        Total(f64::NAN),
        Total(f64::INFINITY),
        Total(f64::NEG_INFINITY),
    ]);
    v.sort();
    assert!(v.windows(2).all(|w| w[0] <= w[1]));
    // sort and binary_search agree: every element is found at an index holding an equal element
    for x in &v {
        let i = v.binary_search(x).expect("present element must be found");
        assert_eq!(v[i], *x);
    }
    // consistency: a < b, a == b, a > b are mutually exclusive and match cmp
    for _ in 0..2000 {
        let a = v[rng.below(v.len() as u64) as usize];
        let b = v[rng.below(v.len() as u64) as usize];
        let flags = [a < b, a == b, a > b];
        assert_eq!(flags.iter().filter(|f| **f).count(), 1);
        assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
        assert_eq!(a.cmp(&b), b.cmp(&a).reverse(), "antisymmetry");
    }
    assert!(
        Total(-0.0) < Total(0.0),
        "total order distinguishes signed zeros"
    );
    // without a wrapper, the one-liner for ad hoc sorting:
    let mut raw = vec![3.0, f64::NAN, -1.0];
    raw.sort_by(f64::total_cmp);
    assert_eq!(raw[0], -1.0);
    assert!(raw[2].is_nan());
    println!(
        "4. ordering: {} floats incl. NaN/-0 sorted; binary_search agrees with sort",
        v.len()
    );
}

fn main() {
    hash_demo();
    ordering_demo();
    println!("all trait laws verified");
}
