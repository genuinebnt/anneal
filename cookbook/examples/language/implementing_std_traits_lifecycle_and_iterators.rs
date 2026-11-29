//! RECIPE 6452 (language): implementing the std traits, part 4: lifecycle and iterators (`Drop` order, `Clone` vs `Copy`, `Iterator` with `size_hint`, `DoubleEndedIterator`, `ExactSizeIterator`)
//! LEVEL: intermediate
//! Use in: types that own resources, handles and guards, custom iterators over your own data.   Run: cargo run --release --example implementing_std_traits_lifecycle_and_iterators
#![allow(dead_code)]
//!
//! WHAT: part 4 of the std traits tour (part 1 is `implementing_std_traits.rs`). Lifecycle: the order in which Rust
//! drops tuples, vectors, struct fields and locals, and when a type may be `Copy` or only `Clone`. Iterators: an
//! iterator with an exact `size_hint`, iterating from both ends, and `ExactSizeIterator` and `FusedIterator`.
//! WHY: drop order decides when locks are released and files are closed. A wrong `size_hint` or a broken
//! double-ended iterator gives wrong answers to `collect`, `rev` and `enumerate`, not compile errors.
//! HOW: every section prints a line and asserts the law, including seeded random tests (xorshift, no deps).
//!
//! COMMON USES: RAII guards and handles, counting clones, ranges and other custom iterators that work with `rev()`,
//! `len()` and `enumerate().rev()`.
//!
//! Read: The Rust Book ch.15 (Drop)
use std::cell::RefCell;
use std::rc::Rc;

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
// 7. Drop order, Clone vs Copy
// ---------------------------------------------------------------------------------------------------------------

type Log = Rc<RefCell<Vec<&'static str>>>;
struct Noisy(&'static str, Log);
impl Drop for Noisy {
    fn drop(&mut self) {
        self.1.borrow_mut().push(self.0);
    }
}
struct Pair {
    first: Noisy,
    second: Noisy,
}
// Rules: Copy requires Clone and every field Copy; a type that implements Drop (or owns heap data) can never be Copy,
// because a bitwise duplicate would run the destructor twice. Clone for Copy types should just be `*self`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: i32,
    y: i32,
}
// let `Clone` be explicit and meaningful when it is not free: here we count how many deep copies happen.
struct Counted {
    payload: Vec<u8>,
    clones: Rc<RefCell<u32>>,
}
impl Clone for Counted {
    fn clone(&self) -> Self {
        *self.clones.borrow_mut() += 1;
        Counted {
            payload: self.payload.clone(),
            clones: Rc::clone(&self.clones),
        }
    }
}

fn drop_demo() {
    let log: Log = Rc::default();
    {
        let _a = Noisy("local-a", log.clone());
        let _b = Noisy("local-b", log.clone());
        let _pair = Pair {
            first: Noisy("field-1", log.clone()),
            second: Noisy("field-2", log.clone()),
        };
        let _v = vec![Noisy("vec-0", log.clone()), Noisy("vec-1", log.clone())];
        let _t = (Noisy("tuple-0", log.clone()), Noisy("tuple-1", log.clone()));
        let moved = Noisy("moved", log.clone());
        drop(moved); // explicit drop runs immediately
        assert_eq!(*log.borrow(), ["moved"]);
        let _ = Noisy("underscore", log.clone()); // `_` pattern drops at once, `_x` lives to scope end
        assert_eq!(*log.borrow(), ["moved", "underscore"]);
    }
    // locals drop in REVERSE declaration order; fields, tuple and Vec elements drop in DECLARATION order
    assert_eq!(
        *log.borrow(),
        [
            "moved",
            "underscore",
            "tuple-0",
            "tuple-1",
            "vec-0",
            "vec-1",
            "field-1",
            "field-2",
            "local-b",
            "local-a"
        ]
    );

    let p = Point { x: 1, y: 2 };
    let q = p; // copy, p still usable
    assert_eq!(p, q);
    let clones = Rc::new(RefCell::new(0));
    let c = Counted {
        payload: vec![1, 2, 3],
        clones: clones.clone(),
    };
    let d = c.clone();
    let _e = d.clone();
    assert_eq!(*clones.borrow(), 2);
    assert_eq!(c.payload, d.payload);
    // let moved_twice = c; let again = c;  // error[E0382]: use of moved value `c` (Counted is Clone, not Copy)
    println!(
        "7. drop order verified: {:?}",
        RefCell::borrow(&log).iter().skip(2).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------------------------------------------
// 8. Iterator with size_hint, DoubleEndedIterator, ExactSizeIterator
// ---------------------------------------------------------------------------------------------------------------

/// Yields i*i for i in lo..hi. Because it knows its exact length it can promise ExactSize and run backwards.
#[derive(Debug, Clone)]
struct Squares {
    lo: u32,
    hi: u32,
}
impl Iterator for Squares {
    type Item = u64;
    fn next(&mut self) -> Option<u64> {
        (self.lo < self.hi).then(|| {
            let i = self.lo as u64;
            self.lo += 1;
            i * i
        })
    }
    // size_hint is an optimisation hint for `collect`/`Vec::with_capacity`; ExactSizeIterator makes it a promise.
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = (self.hi - self.lo) as usize;
        (n, Some(n))
    }
}
impl DoubleEndedIterator for Squares {
    fn next_back(&mut self) -> Option<u64> {
        (self.lo < self.hi).then(|| {
            self.hi -= 1;
            let i = self.hi as u64;
            i * i
        })
    }
}
// `len()` has a default implementation built on size_hint and it asserts lower == upper: that is the whole contract.
impl ExactSizeIterator for Squares {}
impl std::iter::FusedIterator for Squares {} // once None, always None: true here, and lets adapters skip a guard

fn iterator_demo() {
    let mut rng = Rng(5);
    for _ in 0..500 {
        let lo = rng.below(20) as u32;
        let hi = lo + rng.below(30) as u32;
        let it = Squares { lo, hi };
        assert_eq!(it.len(), (hi - lo) as usize);
        let fwd: Vec<u64> = it.clone().collect();
        assert_eq!(
            fwd.len(),
            it.len(),
            "len matches the number of items actually produced"
        );
        let mut back: Vec<u64> = it.clone().rev().collect();
        back.reverse();
        assert_eq!(
            fwd, back,
            "rev() yields the same items in the opposite order"
        );
        // interleave next / next_back until they meet: each item exactly once, len decreasing by one each step
        let mut it2 = it.clone();
        let mut seen = Vec::new();
        let mut left = it2.len();
        loop {
            let item = if seen.len() % 2 == 0 {
                it2.next()
            } else {
                it2.next_back()
            };
            match item {
                Some(x) => {
                    left -= 1;
                    assert_eq!(it2.len(), left);
                    seen.push(x);
                }
                None => break,
            }
        }
        seen.sort();
        let mut sorted = fwd.clone();
        sorted.sort();
        assert_eq!(seen, sorted);
        assert_eq!(it2.next(), None);
    }
    // payoff of ExactSizeIterator: `enumerate().rev()` and `zip().rev()` only compile with exact sizes
    let ranked: Vec<(usize, u64)> = Squares { lo: 1, hi: 5 }.enumerate().rev().collect();
    assert_eq!(ranked, vec![(3, 16), (2, 9), (1, 4), (0, 1)]);
    println!(
        "8. iterator: 500 random ranges, len/rev/interleaving verified; enumerate().rev() = {ranked:?}"
    );
}

fn main() {
    drop_demo();
    iterator_demo();
    println!("all trait laws verified");
}
