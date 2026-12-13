//! RECIPE 450 (language): implementing the std traits for your own collection and value types
//! LEVEL: intermediate
//! Use in: library types, small collections, containers shared across threads.   Run: cargo run --release --example implementing_std_traits
#![allow(dead_code)]
//!
//! WHAT: a tour of the std traits you implement by hand (not derive), each with a law or consistency test. This
//! first part covers collections (`FromIterator`, `Extend`, three `IntoIterator` impls, `Index`, `Deref`), the auto
//! traits (`Send`/`Sync`), and a checklist of which traits your type should implement.
//! The tour goes on in four more files: keys and ordering (`implementing_std_traits_keys_and_ordering.rs`), formatting
//! and conversions (`implementing_std_traits_formatting_and_conversions.rs`), lifecycle and iterators
//! (`implementing_std_traits_lifecycle_and_iterators.rs`), and operators and I/O (`implementing_std_traits_operators_and_io.rs`).
//! WHY: users of your type expect it to compose with `collect()`, `for` loops, `HashMap`, `sort`, `{:>8}` and `?`.
//! Each trait carries a *law* the compiler cannot check; breaking it gives wrong answers, not compile errors.
//! HOW: every section prints a line and asserts the law, including seeded random tests (xorshift, no deps).
//!
//! COMMON USES: sorted/unique collections, matrices and grids indexed as `m[(row, col)]`, collections shared across
//! threads behind `Arc<Mutex<_>>`.
//!
//! Read: The Rust API Guidelines, Interoperability https://rust-lang.github.io/api-guidelines/interoperability.html
//! Read: std::ops::Index https://doc.rust-lang.org/std/ops/trait.Index.html ; The Rust Book ch.15 (Deref)
use std::cell::RefCell;
use std::fmt;
use std::ops::{Deref, DerefMut, Index, IndexMut};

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
// 1. Collections: SortedVec keeps an invariant (always sorted), Bag has none.
// ---------------------------------------------------------------------------------------------------------------

/// A Vec that is always sorted. The invariant is why it must NOT implement `DerefMut` or `IntoIterator for &mut`:
/// handing out `&mut [T]` would let callers break the order and make `binary_search` lie.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct SortedVec<T>(Vec<T>);

impl<T: Ord> SortedVec<T> {
    fn new() -> Self {
        SortedVec(Vec::new())
    }
    fn insert(&mut self, x: T) {
        // partition_point is a binary search; inserting after equal elements keeps insertion order stable
        let i = self.0.partition_point(|y| *y <= x);
        self.0.insert(i, x);
    }
}

// FromIterator is what makes `.collect::<SortedVec<_>>()` work. Re-establish the invariant once, at the end.
impl<T: Ord> FromIterator<T> for SortedVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut v: Vec<T> = iter.into_iter().collect();
        v.sort(); // stable; O(n log n) once is cheaper than n inserts
        SortedVec(v)
    }
}
// Extend: same idea. std also offers `Extend<&'a T>` for Copy types, so `v.extend(&other)` works; mirror that.
impl<T: Ord> Extend<T> for SortedVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        self.0.extend(iter);
        self.0.sort(); // timsort is close to O(n) on a sorted prefix plus a short tail
    }
}
impl<'a, T: Ord + Copy + 'a> Extend<&'a T> for SortedVec<T> {
    fn extend<I: IntoIterator<Item = &'a T>>(&mut self, iter: I) {
        self.extend(iter.into_iter().copied());
    }
}
// Owned iteration: name the std iterator type so callers can store it. (`impl Trait` in assoc types is unstable.)
impl<T> IntoIterator for SortedVec<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
// Shared iteration: `for x in &sorted`.
impl<'a, T> IntoIterator for &'a SortedVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
// Read-only Deref to a slice: gives len, first, iter, binary_search, windows ... for free. Appropriate here because a
// SortedVec "is a sorted slice" for all read purposes. NOT appropriate as general newtype inheritance: Deref is for
// smart pointers / owning wrappers of a borrowed form (Vec -> [T], String -> str), and method resolution through it is
// invisible to readers. There is deliberately no DerefMut and no `&mut` IntoIterator.
impl<T> Deref for SortedVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

/// Unordered bag: no invariant, so the full trio of `IntoIterator` impls plus `DerefMut` is fine.
#[derive(Clone, PartialEq, Eq, Default)]
struct Bag<T>(Vec<T>);

impl<T> FromIterator<T> for Bag<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Bag(iter.into_iter().collect())
    }
}
impl<T> Extend<T> for Bag<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        self.0.extend(iter);
    }
}
impl<T> IntoIterator for Bag<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
impl<'a, T> IntoIterator for &'a Bag<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
// `for x in &mut bag` lets callers modify elements in place (but not add or remove: the iterator borrows the Vec).
impl<'a, T> IntoIterator for &'a mut Bag<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}
impl<T> Deref for Bag<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}
impl<T> DerefMut for Bag<T> {
    // a `&mut [T]` cannot change the length, so no invariant can be broken: DerefMut is safe to offer.
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}
// Custom Debug via debug_list: prints like a list and honours `{:#?}` pretty printing for free.
impl<T: fmt::Debug> fmt::Debug for Bag<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.iter()).finish()
    }
}

fn collections_demo() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    // law: collect == new + insert one by one; the result is sorted; extend == collect of the concatenation
    for _ in 0..200 {
        let xs: Vec<i32> = (0..rng.below(40))
            .map(|_| rng.below(50) as i32 - 25)
            .collect();
        let ys: Vec<i32> = (0..rng.below(20))
            .map(|_| rng.below(50) as i32 - 25)
            .collect();
        let collected: SortedVec<i32> = xs.iter().copied().collect();
        let mut inserted = SortedVec::new();
        for &x in &xs {
            inserted.insert(x);
        }
        assert_eq!(collected, inserted, "FromIterator and insert agree");
        assert!(
            collected.windows(2).all(|w| w[0] <= w[1]),
            "sorted invariant (via Deref)"
        );

        let mut extended = collected.clone();
        extended.extend(&ys); // Extend<&T>
        let both: SortedVec<i32> = xs.iter().chain(ys.iter()).copied().collect();
        assert_eq!(extended, both, "extend == collect of concatenation");

        // the three IntoIterator impls must agree on contents and order
        let by_ref: Vec<i32> = (&extended).into_iter().copied().collect();
        let by_deref: Vec<i32> = extended.iter().copied().collect();
        let by_val: Vec<i32> = extended.clone().into_iter().collect();
        assert!(by_ref == by_deref && by_deref == by_val);
    }

    let mut bag: Bag<i32> = (1..=4).collect();
    for x in &mut bag {
        *x *= 10; // &mut IntoIterator
    }
    bag[0] = 7; // IndexMut arrives through DerefMut to [T]
    bag.sort_by(|a, b| b.cmp(a)); // slice methods through DerefMut
    bag.extend([5]);
    assert_eq!(format!("{bag:?}"), "[40, 30, 20, 7, 5]");
    assert_eq!(bag.into_iter().sum::<i32>(), 102);
    println!(
        "1. collections: FromIterator/Extend/IntoIterator x3/Deref verified on 200 random cases"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// 2. Index / IndexMut and the panic-vs-get convention
// ---------------------------------------------------------------------------------------------------------------

/// Row-major matrix. Convention (same as slices and HashMap): `m[(r, c)]` PANICS when out of range,
/// `m.get(r, c)` returns `Option` for callers that cannot know the bounds in advance.
#[derive(Debug, Clone, PartialEq)]
struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}
impl Matrix {
    fn zeros(rows: usize, cols: usize) -> Self {
        Matrix {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }
    fn offset(&self, r: usize, c: usize) -> Option<usize> {
        // check each axis: `r * cols + c` alone would let (0, cols) alias (1, 0)
        (r < self.rows && c < self.cols).then(|| r * self.cols + c)
    }
    fn get(&self, r: usize, c: usize) -> Option<&f64> {
        self.offset(r, c).map(|i| &self.data[i])
    }
    fn get_mut(&mut self, r: usize, c: usize) -> Option<&mut f64> {
        self.offset(r, c).map(|i| &mut self.data[i])
    }
}
impl Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (r, c): (usize, usize)) -> &f64 {
        // `Index` must return a reference, so it cannot return Option: the panic is the contract.
        self.get(r, c).unwrap_or_else(|| {
            panic!(
                "index ({r}, {c}) out of range for {}x{} matrix",
                self.rows, self.cols
            )
        })
    }
}
impl IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut f64 {
        let (rows, cols) = (self.rows, self.cols);
        self.get_mut(r, c)
            .unwrap_or_else(|| panic!("index ({r}, {c}) out of range for {rows}x{cols} matrix"))
    }
}

fn index_demo() {
    let mut m = Matrix::zeros(2, 3);
    m[(1, 2)] = 5.0;
    m[(0, 0)] += 1.5;
    assert_eq!(m[(1, 2)], 5.0);
    assert_eq!(m.get(1, 2), Some(&5.0));
    assert_eq!(m.get(0, 3), None, "column 3 must not alias row 1 col 0");
    assert_eq!(m.get(2, 0), None);
    // verify the panic convention without spamming stderr
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(|| {
        let m = Matrix::zeros(2, 2);
        m[(2, 0)]
    });
    std::panic::set_hook(prev);
    assert!(r.is_err(), "out-of-range Index must panic");
    println!(
        "2. index: m[(1,2)]={} get(0,3)={:?}, out-of-range index panics",
        m[(1, 2)],
        m.get(0, 3)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// 9. Auto traits: Send / Sync
// ---------------------------------------------------------------------------------------------------------------

fn assert_send_sync<T: Send + Sync>() {}
fn assert_send<T: Send>() {}

/*  Send/Sync are AUTO traits: a struct is Send/Sync iff all fields are. You almost never implement them; you
*lose* them by adding a field that is not thread-safe. This does NOT compile:

    use std::rc::Rc;
    struct Handle { shared: Rc<i32> }        // Rc has a non-atomic refcount => !Send, !Sync
    fn needs_send<T: Send>(_: T) {}
    needs_send(Handle { shared: Rc::new(1) });
    // error[E0277]: `Rc<i32>` cannot be sent between threads safely
    //   = help: within `Handle`, the trait `Send` is not implemented for `Rc<i32>`

Likewise `Cell`/`RefCell` are Send but !Sync (interior mutability without locks), and a raw pointer field makes a
type neither. Fix by choosing Arc/Mutex/atomics, never by `unsafe impl Send` unless you can prove the invariant. */

fn send_sync_demo() {
    assert_send_sync::<SortedVec<i32>>(); // Vec<i32> inside, so automatically both
    assert_send_sync::<Bag<String>>();
    assert_send_sync::<Matrix>();
    assert_send::<RefCell<i32>>(); // Send but not Sync: movable between threads, not shareable by reference
    // `Counted` (part 4, implementing_std_traits_lifecycle_and_iterators.rs) holds an Rc, so it is !Send: with it in
    // scope, uncommenting the next line fails to compile (E0277):
    // assert_send::<Counted>();
    let shared = std::sync::Arc::new(std::sync::Mutex::new(Bag::<u32>::default()));
    let handles: Vec<_> = (0..4)
        .map(|t| {
            let shared = shared.clone();
            std::thread::spawn(move || shared.lock().unwrap().extend([t; 3]))
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(shared.lock().unwrap().len(), 12);
    println!("9. auto traits: Bag is Send+Sync, so Arc<Mutex<Bag>> works across 4 threads");
}

// ---------------------------------------------------------------------------------------------------------------
// 12. Checklist
// ---------------------------------------------------------------------------------------------------------------

fn checklist() {
    // From the API Guidelines C-COMMON-TRAITS, C-CONV-TRAITS, C-COLLECT, C-SEND-SYNC, C-GOOD-ERR, C-DEREF:
    // https://rust-lang.github.io/api-guidelines/interoperability.html
    let rows = [
        (
            "Debug",
            "every public type",
            "derive; hand-write to redact secrets (C-DEBUG)",
        ),
        (
            "Clone",
            "owned data, non-resource",
            "derive; Copy only if small, no Drop, all fields Copy",
        ),
        (
            "PartialEq/Eq",
            "values compared by content",
            "derive; Eq unless floats; keep == and Hash in step",
        ),
        (
            "Hash",
            "if used as a map key",
            "must agree with Eq; hash what Eq compares",
        ),
        (
            "PartialOrd/Ord",
            "if there is a natural order",
            "Ord = total, agree with Eq; floats need total_cmp",
        ),
        (
            "Default",
            "when an obvious 'empty' exists",
            "derive if zero values are right, else manual",
        ),
        (
            "Display",
            "user-facing text",
            "use f.pad / pad_integral to honour width, fill, precision",
        ),
        (
            "FromStr",
            "has a canonical text form",
            "round trip with Display; real error type",
        ),
        (
            "From/TryFrom",
            "lossless / fallible conversions",
            "never impl Into; TryFrom for validation",
        ),
        (
            "AsRef/Borrow",
            "cheap view / map-key lookup",
            "Borrow only if Eq+Hash+Ord match the borrowed form",
        ),
        (
            "FromIterator/Extend",
            "any collection",
            "collect() and extend() of the same items agree",
        ),
        (
            "IntoIterator x3",
            "any collection",
            "owned, &, and &mut only if no invariant is at risk",
        ),
        (
            "Deref",
            "smart pointers only",
            "read-only unless any &mut [T] is safe; not for inheritance",
        ),
        (
            "Error",
            "every error type",
            "Display = this level, source() = cause; Send+Sync+'static",
        ),
        (
            "Send/Sync",
            "automatic",
            "check with assert_send_sync::<T>(); avoid unsafe impl",
        ),
        (
            "Read/Write",
            "byte sources and sinks",
            "short reads/writes are legal; Ok(0) read = EOF",
        ),
    ];
    println!("12. which traits should my type implement?");
    println!(
        "    {:<20} {:<32} {}",
        "trait", "implement when", "law / note"
    );
    for (t, when, note) in rows {
        println!("    {t:<20} {when:<32} {note}");
    }
    assert!(rows.len() >= 16);
}

fn main() {
    collections_demo();
    index_demo();
    send_sync_demo();
    checklist();
    println!("all trait laws verified");
}
