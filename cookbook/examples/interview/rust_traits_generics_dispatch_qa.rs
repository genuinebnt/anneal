//! RECIPE 602 (interview): Traits and generics questions: static vs dynamic dispatch, choosing generics or `dyn`, object safety, `impl Trait`, and trait bounds.
//! LEVEL: advanced
//! Use in: interview preparation, API design reviews ("generic or dyn?"), explaining E0038/E0308/E0599 errors.   Run: cargo run --release --example rust_traits_generics_dispatch_qa
//! COMMON USES: plugin systems, heterogeneous collections behind `Box<dyn Trait>`, builder/config APIs, functions that return iterators.
#![allow(dead_code)]
//! Read: https://www.lurklurk.org/effective-rust/generics.html (Item 12: generics vs trait objects)
//! Read: https://quinedot.github.io/rust-learning/dyn-trait-vs.html
//! Part 1 of 3 of the traits and generics questions. Next: rust_traits_generics_dispatch_qa_assoc_types_and_closures.rs (Q6-Q10).
//!
//! QUESTION BANK
//! Q1. Generics vs `dyn Trait`: what is static vs dynamic dispatch and what is a fat pointer? [Medium] [asked: very common]
//! Q2. When do you choose generics and when trait objects? [Medium] [asked: very common]
//! Q3. What is object safety (dyn compatibility)? Which traits cannot be `dyn`? [Hard] [asked: very common]
//! Q4. `impl Trait` in argument and return position: how do they differ from generics and `Box<dyn>`? [Medium] [asked: very common]
//! Q5. Trait bounds, `where` clauses and conditional method availability. [Easy] [asked: common]

use std::fmt::{Debug, Display};
use std::mem::{size_of, size_of_val};
use std::ops::Add;

// ---------------------------------------------------------------------------
// Q1. generics vs dyn
// ---------------------------------------------------------------------------
/// ANSWER: A generic function is MONOMORPHISED: the compiler generates one specialised copy per
/// concrete type, call targets are known statically, can be inlined, and `&T` is a thin pointer.
/// `&dyn Trait` is a FAT pointer {data ptr, vtable ptr}; a call loads the function address from the
/// vtable (an indirect call, usually not inlined) and one copy of the code serves all types. The
/// vtable also holds drop glue, size and alignment.
///
/// REALLY TESTING: do you know both mechanisms and their cost model.
/// WRONG: "dyn is slow" (an indirect call is a few ns; matters only in hot loops) or "generics are runtime".
/// FOLLOW-UP: what is the size of `Box<dyn Trait>`? Two words. Of `&dyn Trait`? Two words.
trait Shape {
    fn area(&self) -> f64;
    fn name(&self) -> String {
        "shape".into()
    }
}
struct Sq(f64);
struct Circle(f64);
impl Shape for Sq {
    fn area(&self) -> f64 {
        self.0 * self.0
    }
    fn name(&self) -> String {
        "sq".into()
    }
}
impl Shape for Circle {
    fn area(&self) -> f64 {
        3.0 * self.0 * self.0
    }
}
fn area_static<T: Shape>(s: &T) -> f64 {
    s.area() // monomorphised: area_static::<Sq> and area_static::<Circle> are separate functions
}
fn area_dyn(s: &dyn Shape) -> f64 {
    s.area() // one function, indirect call through the vtable
}
fn q1_static_vs_dynamic() {
    assert_eq!(area_static(&Sq(2.0)), 4.0);
    assert_eq!(area_dyn(&Circle(1.0)), 3.0);
    assert_eq!(size_of::<&Sq>(), size_of::<usize>());
    assert_eq!(size_of::<&dyn Shape>(), 2 * size_of::<usize>());
    assert_eq!(size_of::<Box<dyn Shape>>(), 2 * size_of::<usize>());
    // Two different monomorphisations are different functions:
    let f1: fn(&Sq) -> f64 = area_static::<Sq>;
    let f2: fn(&Circle) -> f64 = area_static::<Circle>;
    assert_ne!(f1 as usize, f2 as usize);
    // The size of the pointee is recorded in the vtable:
    let shapes: [&dyn Shape; 2] = [&Sq(1.0), &Circle(1.0)];
    assert_eq!(size_of_val(shapes[0]), 8);
    assert_eq!(
        shapes.iter().map(|s| s.name()).collect::<Vec<_>>(),
        ["sq", "shape"]
    );
}

// ---------------------------------------------------------------------------
// Q2. choosing
// ---------------------------------------------------------------------------
/// ANSWER: Choose GENERICS when types are known at compile time and speed matters (inlining,
/// zero-cost), when you need trait features that are not object-safe (returning `Self`, generic methods,
/// associated consts), or when you want to constrain two values to the SAME type. Choose `dyn Trait`
/// for HETEROGENEOUS collections (`Vec<Box<dyn Shape>>`), plugin/open sets chosen at runtime, to cut
/// code bloat and compile time, and to keep type signatures simple. Costs: generics => code size and
/// longer compiles; dyn => indirection, no inlining, heap often needed, restricted trait features.
/// Effective Rust item 12 states the same trade-off.
///
/// REALLY TESTING: engineering trade-off reasoning, not dogma.
/// WRONG: "always use generics for performance" / "always dyn to avoid bloat".
/// FOLLOW-UP: can you get the best of both? Yes: generic outer function, thin non-generic inner
/// function (`fn f<P: AsRef<Path>>(p: P) { inner(p.as_ref()) }`).
fn total_area_generic<T: Shape>(items: &[T]) -> f64 {
    items.iter().map(|s| s.area()).sum()
}
fn total_area_dyn(items: &[Box<dyn Shape>]) -> f64 {
    items.iter().map(|s| s.area()).sum()
}
fn pair_same<T: Shape>(_a: &T, _b: &T) {}
fn q2_choosing() {
    let squares = [Sq(1.0), Sq(2.0)];
    assert_eq!(total_area_generic(&squares), 5.0);
    // Heterogeneous: only dyn can do it.
    let mixed: Vec<Box<dyn Shape>> = vec![Box::new(Sq(1.0)), Box::new(Circle(1.0))];
    assert_eq!(total_area_dyn(&mixed), 4.0);
    // FAILING (E0308): generics force a single type: `[Sq(1.0), Circle(1.0)]` mixes types in an array.
    // FAILING (E0308): pair_same(&Sq(1.0), &Circle(1.0));  // expected `&Sq`, found `&Circle`
    pair_same(&Sq(1.0), &Sq(2.0));
    // Generic outer / non-generic inner trick (one copy of the heavy body):
    fn read_len<S: AsRef<str>>(s: S) -> usize {
        fn inner(s: &str) -> usize {
            s.len()
        }
        inner(s.as_ref())
    }
    assert_eq!(read_len("abc") + read_len(String::from("de")), 5);
}

// ---------------------------------------------------------------------------
// Q3. object safety
// ---------------------------------------------------------------------------
/// ANSWER: A trait can be used as `dyn Trait` only if the compiler can build a vtable and call every
/// method without knowing `Self`. It is NOT dyn-compatible when it: (1) requires `Self: Sized`;
/// (2) has a method returning `Self` or taking `Self` by value in args beyond the receiver
/// (unsized/unknown size); (3) has generic methods (infinite vtable); (4) has associated consts;
/// (5) has a static method without a receiver; (6) uses `Self` in supertrait bounds like `PartialEq`/`Clone`
/// (they mention `Self`). Fix by adding `where Self: Sized` to the offending methods (they are
/// then simply not callable on the trait object) or by a different signature (e.g. clone-box).
/// The error is E0038.
///
/// REALLY TESTING: do you know the rules and the escape hatches.
/// WRONG: "traits with generics cannot be objects" (generic TRAITS can; generic METHODS cannot).
/// FOLLOW-UP: how do you clone a `Box<dyn Trait>`? Add `fn box_clone(&self) -> Box<dyn Trait>`.
// FAILING (E0038): the trait cannot be made into an object
//   trait Bad {
//       const ID: u32;                 // associated const
//       fn dup(&self) -> Self;         // returns Self
//       fn gen<T: Debug>(&self, t: T); // generic method
//       fn make() -> u32;              // no receiver
//   }
//   let _: Box<dyn Bad>;               // error[E0038]: the trait `Bad` is not dyn compatible
trait Animal {
    fn name(&self) -> String;
    // Opt out of the vtable with `where Self: Sized`: still available on concrete types.
    fn dup(&self) -> Self
    where
        Self: Sized;
    fn describe<T: Debug>(&self, extra: T) -> String
    where
        Self: Sized,
    {
        format!("{} {:?}", self.name(), extra)
    }
    fn create() -> Self
    where
        Self: Sized;
    // Clone-box: the object-safe replacement for `dup`.
    fn box_clone(&self) -> Box<dyn Animal>;
}
#[derive(Clone)]
struct Dog(u8);
impl Animal for Dog {
    fn name(&self) -> String {
        format!("dog{}", self.0)
    }
    fn dup(&self) -> Self {
        self.clone()
    }
    fn create() -> Self {
        Dog(0)
    }
    fn box_clone(&self) -> Box<dyn Animal> {
        Box::new(self.clone())
    }
}
impl Clone for Box<dyn Animal> {
    fn clone(&self) -> Self {
        self.box_clone()
    }
}
fn q3_object_safety() {
    let b: Box<dyn Animal> = Box::new(Dog(7)); // compiles thanks to the `where Self: Sized` escapes
    let c = b.clone(); // via box_clone
    assert_eq!(c.name(), "dog7");
    let d = Dog::create().dup();
    assert_eq!(d.describe(42), "dog0 42"); // generic method works on the concrete type
    // b.describe(1);      // error: the `describe` method cannot be invoked on a trait object
    // b.dup();            // same
}

// ---------------------------------------------------------------------------
// Q4. impl Trait
// ---------------------------------------------------------------------------
/// ANSWER: In ARGUMENT position `fn f(x: impl Display)` is sugar for an anonymous generic
/// (`fn f<T: Display>(x: T)`), still static dispatch (but callers cannot use turbofish). In RETURN
/// position `fn f() -> impl Iterator<Item = u8>` means "one specific concrete type that I do not
/// name", chosen by the callee and fixed per function; it is still static dispatch with no allocation.
/// Because it is ONE type, returning different types from different branches fails (E0308); use
/// `Box<dyn Trait>` (dynamic) or an enum/`Either` instead.
///
/// REALLY TESTING: the difference between "caller chooses" (arg) and "callee chooses" (return).
/// WRONG: "impl Trait return is dynamic dispatch / boxes".
/// FOLLOW-UP: can `impl Trait` appear in a trait method return? Yes (RPITIT, stable since 1.75).
fn show_all(items: &[impl Display]) -> String {
    items
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}
fn evens(limit: u32) -> impl Iterator<Item = u32> {
    (0..limit).filter(|n| n % 2 == 0)
}
// FAILING (E0308): `if` and `else` have incompatible types (two distinct opaque/closure types)
//   fn pick(flag: bool) -> impl Iterator<Item = u32> {
//       if flag { (0..3).map(|x| x) } else { (0..3).filter(|_| true) }   // different types
//   }
// FIXED 1: Box<dyn Iterator> (allocation + dynamic dispatch)
fn pick_boxed(flag: bool) -> Box<dyn Iterator<Item = u32>> {
    if flag {
        Box::new(0..3)
    } else {
        Box::new((0..6).filter(|n| n % 2 == 1))
    }
}
// FIXED 2: make both branches one type
fn pick_same(flag: bool) -> impl Iterator<Item = u32> {
    (0..6u32).filter(move |n| flag || n % 2 == 1)
}
trait Source {
    fn items(&self) -> impl Iterator<Item = u32>; // return-position impl Trait in traits
}
struct Three;
impl Source for Three {
    fn items(&self) -> impl Iterator<Item = u32> {
        1..=3
    }
}
fn q4_impl_trait() {
    assert_eq!(show_all(&[1, 2, 3]), "1,2,3");
    assert_eq!(evens(7).collect::<Vec<_>>(), [0, 2, 4, 6]);
    assert_eq!(pick_boxed(true).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(pick_boxed(false).collect::<Vec<_>>(), [1, 3, 5]);
    assert_eq!(pick_same(true).count(), 6);
    assert_eq!(Three.items().sum::<u32>(), 6);
    // the opaque iterator has the size of the concrete adapter, not a box:
    assert!(size_of_val(&evens(7)) <= 16);
}

// ---------------------------------------------------------------------------
// Q5. bounds / where
// ---------------------------------------------------------------------------
/// ANSWER: A bound `T: A + B` restricts which types a generic accepts and what you may do with them.
/// `where` clauses are equivalent but allow bounds on arbitrary types (`Vec<T>: Debug`,
/// `for<'a> &'a T: Add`) and read better with many bounds. An `impl<T: Display> Wrapper<T> { .. }`
/// block makes methods available CONDITIONALLY, only when T satisfies the bound.
///
/// REALLY TESTING: reading and writing signatures, conditional impls.
/// WRONG: "bounds are checked at runtime".
/// FOLLOW-UP: what is a higher-ranked bound (`for<'a> Fn(&'a str) -> &'a str`)? Works for every lifetime.
struct Wrapper<T>(T);
impl<T> Wrapper<T> {
    fn inner(&self) -> &T {
        &self.0
    }
}
impl<T: Display> Wrapper<T> {
    fn show(&self) -> String {
        format!("[{}]", self.0)
    }
}
fn largest<T>(xs: &[T]) -> Option<&T>
where
    T: PartialOrd,
{
    let mut it = xs.iter();
    let mut best = it.next()?;
    for x in it {
        if x > best {
            best = x;
        }
    }
    Some(best)
}
fn sum_refs<T>(xs: &[T]) -> T
where
    T: Default,
    for<'a> &'a T: Add<&'a T, Output = T>, // bound on a reference type, only expressible in `where`
{
    let mut acc = T::default();
    for x in xs {
        acc = &acc + x;
    }
    acc
}
fn apply_to_all<F>(f: F, items: &[&str]) -> Vec<String>
where
    F: for<'a> Fn(&'a str) -> &'a str,
{
    items.iter().map(|s| f(s).to_string()).collect()
}
fn q5_bounds() {
    assert_eq!(Wrapper(5).show(), "[5]");
    assert_eq!(*Wrapper(vec![1]).inner(), vec![1]); // `show` unavailable for Vec<i32> (no Display)
    // Wrapper(vec![1]).show();   // error[E0599]: method `show` exists but its trait bounds were not satisfied
    assert_eq!(largest(&[3, 9, 2]), Some(&9));
    assert_eq!(largest(&[1.5, 0.5]), Some(&1.5));
    assert_eq!(largest::<i32>(&[]), None);
    assert_eq!(apply_to_all(|s| s.trim(), &[" a ", "b "]), ["a", "b"]);
    assert_eq!(sum_refs(&[1, 2, 3]), 6);
}

fn main() {
    q1_static_vs_dynamic();
    println!("Q1: ok");
    q2_choosing();
    println!("Q2: ok");
    q3_object_safety();
    println!("Q3: ok");
    q4_impl_trait();
    println!("Q4: ok");
    q5_bounds();
    println!("Q5: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_and_dynamic_dispatch_give_the_same_area() {
        let (s, c) = (Sq(2.0), Circle(1.0));
        assert_eq!(area_static(&s), area_dyn(&s));
        assert_eq!(area_static(&c), area_dyn(&c));
    }

    #[test]
    fn a_trait_object_reference_is_two_words() {
        assert_eq!(size_of::<&dyn Shape>(), 2 * size_of::<usize>());
        assert_eq!(size_of::<&Sq>(), size_of::<usize>());
    }

    #[test]
    fn both_fixes_for_two_iterator_types_give_the_odd_numbers() {
        assert_eq!(pick_boxed(false).collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(pick_same(false).collect::<Vec<_>>(), [1, 3, 5]);
    }

    #[test]
    fn bounds_in_where_clauses() {
        assert_eq!(largest(&[1.5, -2.0, 3.25]), Some(&3.25));
        assert_eq!(largest::<i32>(&[]), None);
        assert_eq!(sum_refs(&[1, 2, 3]), 6);
    }
}
