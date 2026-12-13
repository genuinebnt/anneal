//! RECIPE 5253 (interview): "implement it yourself" Rust questions: the iterator adapters Map, Filter, Zip, Take, Chain and Peekable as generic structs, and Option's combinators on your own enum.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_iterators_and_option
//! COMMON USES: lazy pipelines, extension traits, library-style iterator APIs, combinator chains instead of match ladders.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 5 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_hashmap_and_string.rs (Q6-Q7). Next: implement_std_from_scratch_spinlock_and_scope.rs (Q10-Q11).
//!
//! QUESTION BANK
//! Q8. Implement the iterator adapters Map, Filter, Zip, Take, Chain and Peekable as generic structs. [Medium] [asked: very common]
//! Q9. Re-implement Option's `map`, `and_then`, `filter`, `ok_or`, `zip` and `take` on your own enum. [Easy] [asked: very common]

use std::cell::Cell;
use std::mem;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift.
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

// ---------------------------------------------------------------------------------------------------------------------
// Q8. Implement the iterator adapters Map, Filter, Zip, Take, Chain and Peekable.
// Each adapter is a struct that WRAPS the source iterator (and maybe a closure or counter) and implements `Iterator` by calling the inner `next`.
// Nothing runs until something pulls: that is laziness, and because the adapter types are concrete generics (`MyMap<MyFilter<Iter, P>, F>`) the
// compiler monomorphizes and inlines the whole pipeline: zero-cost, no heap, no dynamic dispatch. An extension trait with a blanket impl
// (`impl<I: Iterator> MyIter for I {}`) makes the methods callable as `v.iter().my_map(..)`, exactly how std puts `map` on every Iterator.
// Rust wrinkle: bounds: `F: FnMut(I::Item) -> B`, the output type `B` becomes `Item`; Filter's predicate gets `&I::Item`; Peekable stores
// `Option<Option<Item>>` (outer: "have I peeked?", inner: the peeked value, possibly end-of-iteration) and `peek` uses `get_or_insert_with`.
// Chain keeps the first iterator in an `Option` and drops it when exhausted (fused behaviour).
// Interviewer is testing: generic struct + trait bound syntax, laziness, `Item` associated types, `FnMut` vs `Fn`, the extension-trait pattern.
// Mistakes: collecting inside `next` (breaks laziness); a `Filter` that calls the predicate by value; Peekable losing the peeked item on `next`.
// Follow-ups: `size_hint`, `DoubleEndedIterator`, `ExactSizeIterator`, `impl Iterator` returns, `Iterator::by_ref`, `fold`-based overrides.
// ---------------------------------------------------------------------------------------------------------------------
struct MyMap<I, F> {
    iter: I,
    f: F,
}
impl<B, I: Iterator, F: FnMut(I::Item) -> B> Iterator for MyMap<I, F> {
    type Item = B;
    fn next(&mut self) -> Option<B> {
        self.iter.next().map(&mut self.f)
    }
}
struct MyFilter<I, P> {
    iter: I,
    pred: P,
}
impl<I: Iterator, P: FnMut(&I::Item) -> bool> Iterator for MyFilter<I, P> {
    type Item = I::Item;
    // The loop is the answer an interviewer wants to see; std's own Filter calls `find` instead.
    #[allow(clippy::while_let_on_iterator)]
    fn next(&mut self) -> Option<I::Item> {
        while let Some(x) = self.iter.next() {
            if (self.pred)(&x) {
                return Some(x);
            }
        }
        None
    }
}
struct MyZip<A, B> {
    a: A,
    b: B,
}
impl<A: Iterator, B: Iterator> Iterator for MyZip<A, B> {
    type Item = (A::Item, B::Item);
    fn next(&mut self) -> Option<Self::Item> {
        let x = self.a.next()?; // stop as soon as either side ends
        let y = self.b.next()?;
        Some((x, y))
    }
}
struct MyTake<I> {
    iter: I,
    n: usize,
}
impl<I: Iterator> Iterator for MyTake<I> {
    type Item = I::Item;
    fn next(&mut self) -> Option<I::Item> {
        if self.n == 0 {
            return None; // do NOT pull from the source: Take must not consume an extra element
        }
        self.n -= 1;
        self.iter.next()
    }
}
struct MyChain<A, B> {
    a: Option<A>,
    b: B,
}
impl<A: Iterator, B: Iterator<Item = A::Item>> Iterator for MyChain<A, B> {
    type Item = A::Item;
    fn next(&mut self) -> Option<A::Item> {
        if let Some(a) = &mut self.a {
            match a.next() {
                Some(x) => return Some(x),
                None => self.a = None,
            }
        }
        self.b.next()
    }
}
struct MyPeekable<I: Iterator> {
    iter: I,
    peeked: Option<Option<I::Item>>,
}
impl<I: Iterator> MyPeekable<I> {
    fn peek(&mut self) -> Option<&I::Item> {
        let it = &mut self.iter;
        self.peeked.get_or_insert_with(|| it.next()).as_ref()
    }
}
impl<I: Iterator> Iterator for MyPeekable<I> {
    type Item = I::Item;
    fn next(&mut self) -> Option<I::Item> {
        match self.peeked.take() {
            Some(v) => v,
            None => self.iter.next(),
        }
    }
}
trait MyIter: Iterator + Sized {
    fn my_map<B, F: FnMut(Self::Item) -> B>(self, f: F) -> MyMap<Self, F> {
        MyMap { iter: self, f }
    }
    fn my_filter<P: FnMut(&Self::Item) -> bool>(self, pred: P) -> MyFilter<Self, P> {
        MyFilter { iter: self, pred }
    }
    fn my_zip<U: IntoIterator>(self, other: U) -> MyZip<Self, U::IntoIter> {
        MyZip {
            a: self,
            b: other.into_iter(),
        }
    }
    fn my_take(self, n: usize) -> MyTake<Self> {
        MyTake { iter: self, n }
    }
    fn my_chain<U: IntoIterator<Item = Self::Item>>(self, other: U) -> MyChain<Self, U::IntoIter> {
        MyChain {
            a: Some(self),
            b: other.into_iter(),
        }
    }
    fn my_peekable(self) -> MyPeekable<Self> {
        MyPeekable {
            iter: self,
            peeked: None,
        }
    }
}
impl<I: Iterator> MyIter for I {}
fn q8() {
    // laziness: nothing runs until pulled
    let calls = Cell::new(0);
    let it = (1..10).my_map(|x| {
        calls.set(calls.get() + 1);
        x * 2
    });
    assert_eq!(calls.get(), 0);
    assert_eq!(it.my_take(3).collect::<Vec<_>>(), vec![2, 4, 6]);
    assert_eq!(calls.get(), 3, "Take must not pull a fourth element");
    // run-length grouping, the classic Peekable use
    let mut p = "aaabccdd".chars().my_peekable();
    let mut groups = Vec::new();
    while let Some(c) = p.next() {
        let mut n = 1;
        while p.peek() == Some(&c) {
            p.next();
            n += 1;
        }
        groups.push((c, n));
    }
    assert_eq!(groups, vec![('a', 3), ('b', 1), ('c', 2), ('d', 2)]);
    let mut r = Rng(0x0808_8080_0808_8080);
    for _ in 0..2000 {
        let a: Vec<i32> = (0..r.range(12)).map(|_| r.range(50) as i32 - 25).collect();
        let b: Vec<i32> = (0..r.range(12)).map(|_| r.range(50) as i32 - 25).collect();
        let n = r.range(15);
        assert_eq!(
            a.iter().my_map(|x| x * 3).collect::<Vec<_>>(),
            a.iter().map(|x| x * 3).collect::<Vec<_>>()
        );
        assert_eq!(
            a.iter().my_filter(|x| **x % 2 == 0).collect::<Vec<_>>(),
            a.iter().filter(|x| **x % 2 == 0).collect::<Vec<_>>()
        );
        assert_eq!(
            a.iter().my_zip(&b).collect::<Vec<_>>(),
            a.iter().zip(&b).collect::<Vec<_>>()
        );
        assert_eq!(
            a.iter().my_take(n).collect::<Vec<_>>(),
            a.iter().take(n).collect::<Vec<_>>()
        );
        assert_eq!(
            a.iter().my_chain(&b).collect::<Vec<_>>(),
            a.iter().chain(&b).collect::<Vec<_>>()
        );
        let composed: Vec<i32> = a
            .iter()
            .copied()
            .my_chain(b.iter().copied())
            .my_filter(|x| x % 3 != 0)
            .my_map(|x| x + 1)
            .my_take(n)
            .collect();
        let want: Vec<i32> = a
            .iter()
            .copied()
            .chain(b.iter().copied())
            .filter(|x| x % 3 != 0)
            .map(|x| x + 1)
            .take(n)
            .collect();
        assert_eq!(composed, want);
        // peekable: interleave peek and next at random, compare with std
        let (mut mine, mut std_p) = (a.iter().my_peekable(), a.iter().peekable());
        for _ in 0..a.len() + 3 {
            if r.range(2) == 0 {
                assert_eq!(mine.peek(), std_p.peek());
            } else {
                assert_eq!(mine.next(), std_p.next());
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q9. Re-implement Option's combinators on your own enum.
// `Maybe<T>` is `Just(T) | Nothing`. `map` transforms the inside; `and_then` (flat_map/bind) chains a step that can itself fail and flattens the nesting;
// `filter` keeps a value only if a predicate holds; `ok_or` converts to `Result`; `zip` pairs two values if both exist; `take` moves the value out leaving
// Nothing (via `mem::replace`). These are what the `?` operator and every `Option` pipeline desugar to.
// Rust wrinkle: methods that consume `self` move the payload; `as_ref()` (Maybe<&T>) lets you map without consuming; `take(&mut self)` needs `mem::replace`
// because you cannot move out of `&mut self`. `unwrap_or` evaluates its argument eagerly: use `unwrap_or_else` for expensive defaults.
// Interviewer is testing: match ergonomics, closure bounds (`FnOnce`), the monadic bind idea, eager vs lazy defaults.
// Mistakes: `and_then` with a closure returning `T` instead of `Maybe<U>` (that is `map`); `take` implemented with `clone`; unwrap in library code.
// Follow-ups: implement `Result::map_err`/`and_then`; `transpose`; `?` on your own type via the unstable `Try` trait (not stable); `Option::as_deref`.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Debug, PartialEq, Clone, Copy)]
enum Maybe<T> {
    Just(T),
    Nothing,
}
impl<T> Maybe<T> {
    fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Maybe<U> {
        match self {
            Maybe::Just(x) => Maybe::Just(f(x)),
            Maybe::Nothing => Maybe::Nothing,
        }
    }
    fn and_then<U, F: FnOnce(T) -> Maybe<U>>(self, f: F) -> Maybe<U> {
        match self {
            Maybe::Just(x) => f(x),
            Maybe::Nothing => Maybe::Nothing,
        }
    }
    fn filter<P: FnOnce(&T) -> bool>(self, p: P) -> Maybe<T> {
        match self {
            Maybe::Just(x) if p(&x) => Maybe::Just(x),
            _ => Maybe::Nothing,
        }
    }
    fn unwrap_or(self, d: T) -> T {
        self.unwrap_or_else(|| d)
    }
    fn unwrap_or_else<F: FnOnce() -> T>(self, f: F) -> T {
        match self {
            Maybe::Just(x) => x,
            Maybe::Nothing => f(),
        }
    }
    fn ok_or<E>(self, e: E) -> Result<T, E> {
        match self {
            Maybe::Just(x) => Ok(x),
            Maybe::Nothing => Err(e),
        }
    }
    fn zip<U>(self, other: Maybe<U>) -> Maybe<(T, U)> {
        match (self, other) {
            (Maybe::Just(a), Maybe::Just(b)) => Maybe::Just((a, b)),
            _ => Maybe::Nothing,
        }
    }
    fn take(&mut self) -> Maybe<T> {
        mem::replace(self, Maybe::Nothing)
    }
    fn as_ref(&self) -> Maybe<&T> {
        match self {
            Maybe::Just(x) => Maybe::Just(x),
            Maybe::Nothing => Maybe::Nothing,
        }
    }
}
impl<T> From<Option<T>> for Maybe<T> {
    fn from(o: Option<T>) -> Self {
        o.map_or(Maybe::Nothing, Maybe::Just)
    }
}
impl<T> From<Maybe<T>> for Option<T> {
    fn from(m: Maybe<T>) -> Self {
        match m {
            Maybe::Just(x) => Some(x),
            Maybe::Nothing => None,
        }
    }
}
fn q9() {
    let mut r = Rng(0x0909_9090_0909_9090);
    let half = |x: i32| if x % 2 == 0 { Some(x / 2) } else { None };
    for _ in 0..2000 {
        let o: Option<i32> = if r.range(4) == 0 {
            None
        } else {
            Some(r.range(40) as i32 - 20)
        };
        let p: Option<i32> = if r.range(4) == 0 {
            None
        } else {
            Some(r.range(40) as i32 - 20)
        };
        let (m, n): (Maybe<i32>, Maybe<i32>) = (o.into(), p.into());
        assert_eq!(Option::from(m.map(|x| x * 2)), o.map(|x| x * 2));
        assert_eq!(
            Option::from(m.and_then(|x| half(x).into())),
            o.and_then(half)
        );
        assert_eq!(Option::from(m.filter(|x| *x > 0)), o.filter(|x| *x > 0));
        assert_eq!(m.unwrap_or(99), o.unwrap_or(99));
        assert_eq!(m.ok_or("none"), o.ok_or("none"));
        assert_eq!(Option::from(m.zip(n)), o.zip(p));
        assert_eq!(
            Option::from(m.as_ref().map(|x| *x + 1)),
            o.as_ref().map(|x| *x + 1)
        );
        let (mut mm, mut oo) = (m, o);
        assert_eq!((Option::from(mm.take()), mm), (oo.take(), Maybe::Nothing));
    }
    // lazy vs eager default
    let hits = Cell::new(0);
    assert_eq!(
        Maybe::Just(1).unwrap_or_else(|| {
            hits.set(hits.get() + 1);
            2
        }),
        1
    );
    assert_eq!(hits.get(), 0);
}

fn main() {
    q8();
    println!("Q8: ok");
    q9();
    println!("Q9: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_are_lazy_and_take_never_pulls_an_extra_item() {
        let pulled = Cell::new(0);
        let it = (1..)
            .my_map(|x| {
                pulled.set(pulled.get() + 1);
                x * 2
            })
            .my_take(3);
        assert_eq!(pulled.get(), 0, "nothing runs before the first next()");
        assert_eq!(it.collect::<Vec<_>>(), [2, 4, 6]);
        assert_eq!(pulled.get(), 3);
    }

    #[test]
    fn maybe_combinators_match_option() {
        let half = |x: i32| {
            if x % 2 == 0 {
                Maybe::Just(x / 2)
            } else {
                Maybe::Nothing
            }
        };
        assert_eq!(Maybe::Just(8).and_then(half).map(|x| x + 1), Maybe::Just(5));
        assert_eq!(Maybe::Just(3).and_then(half), Maybe::Nothing);
        assert_eq!(
            Maybe::Just(4).filter(|x| *x > 9).ok_or("small"),
            Err("small")
        );
        let mut m = Maybe::Just('x');
        assert_eq!((m.take(), m), (Maybe::Just('x'), Maybe::Nothing));
    }
}
