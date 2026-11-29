//! RECIPE 5850 (interview): Traits and generics questions: associated types vs generic parameters, the orphan rule and newtypes, blanket impls and supertraits, and closures as Fn, FnMut and FnOnce.
//! LEVEL: advanced
//! Use in: interview preparation, API design reviews, explaining E0117/E0283/E0373/E0382 errors.   Run: cargo run --release --example rust_traits_generics_dispatch_qa_assoc_types_and_closures
//! COMMON USES: callback registries, extension traits on foreign types, newtype wrappers, closure factories and boxed handlers.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474457/rust-interview-questions-2025-ownership-borrowing-lifetimes-traits-async-await-error-handling-smart-pointers-concurrency/
//! Part 2 of 3 of the traits and generics questions. Before: rust_traits_generics_dispatch_qa.rs (Q1-Q5). Next: rust_traits_generics_dispatch_qa_std_traits.rs (Q11-Q17).
//!
//! QUESTION BANK
//! Q6. Associated types vs generic parameters on a trait (Iterator::Item vs From<T>). [Medium] [asked: very common]
//! Q7. What is the orphan rule? How does the newtype pattern work around it? [Medium] [asked: very common]
//! Q8. Blanket impls, default methods and supertraits. [Medium] [asked: common]
//! Q9. Fn vs FnMut vs FnOnce: which closure implements which? [Medium] [asked: very common]
//! Q10. Storing and returning closures: `Box<dyn Fn + Send + 'static>`, `impl Fn`, `Box<dyn FnOnce>`. [Medium] [asked: common]

use std::fmt::{self, Display};
use std::mem::size_of;

// ---------------------------------------------------------------------------
// Q6. associated types vs generic parameters
// ---------------------------------------------------------------------------
/// ANSWER: An associated type is an OUTPUT of the impl: each implementing type picks exactly one
/// (`impl Iterator for Counter { type Item = u32; }`), so callers do not repeat it and inference
/// is easy. A generic parameter is an INPUT: a type may implement the trait many times with
/// different parameters (`impl From<u8> for X` and `impl From<String> for X`). Use an associated type
/// when there is a single natural choice per implementor; use a parameter when several impls make sense.
///
/// REALLY TESTING: API design: "one impl per type" vs "many".
/// WRONG: "they are interchangeable".
/// FOLLOW-UP: can a type implement `Iterator` twice with different Items? No (coherence).
trait Container {
    type Item; // one per container
    fn first(&self) -> Option<&Self::Item>;
}
struct Bag(Vec<String>);
impl Container for Bag {
    type Item = String;
    fn first(&self) -> Option<&String> {
        self.0.first()
    }
}
fn first_len<C: Container<Item = String>>(c: &C) -> usize {
    c.first().map_or(0, |s| s.len())
}
trait Convert<T> {
    // many per type
    fn convert(&self) -> T;
}
struct Meters(u32);
impl Convert<u64> for Meters {
    fn convert(&self) -> u64 {
        self.0 as u64
    }
}
impl Convert<String> for Meters {
    fn convert(&self) -> String {
        format!("{}m", self.0)
    }
}
fn q6_assoc_vs_generic() {
    assert_eq!(first_len(&Bag(vec!["abc".into()])), 3);
    let m = Meters(5);
    let a: u64 = m.convert(); // the target type selects the impl
    let s: String = m.convert();
    assert_eq!((a, s.as_str()), (5, "5m"));
    // let x = m.convert();   // error[E0283]: type annotations needed (ambiguous: input parameter)
    struct Counter(u32);
    impl Iterator for Counter {
        type Item = u32;
        fn next(&mut self) -> Option<u32> {
            self.0 += 1;
            (self.0 <= 3).then_some(self.0)
        }
    }
    assert_eq!(Counter(0).collect::<Vec<_>>(), [1, 2, 3]); // Item is inferred, never written
}

// ---------------------------------------------------------------------------
// Q7. orphan rule / newtype
// ---------------------------------------------------------------------------
/// ANSWER: You may implement a trait for a type only if the trait OR the type is local to your
/// crate. So `impl Display for Vec<String>` is rejected (E0117: only traits defined in the current
/// crate can be implemented for types defined outside of the crate). The rule prevents two crates
/// from providing conflicting impls (coherence). Workaround: the NEWTYPE pattern, a local tuple
/// struct wrapping the foreign type (zero runtime cost), possibly with `Deref` to forward methods.
///
/// REALLY TESTING: coherence, and a typical practical pattern.
/// WRONG: "you can never add behaviour to std types" (extension traits and newtypes can).
/// FOLLOW-UP: what is an extension trait? A local trait implemented for a foreign type.
// FAILING (E0117): impl Display for Vec<String> { ... }
struct Names(Vec<String>);
impl Display for Names {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]", self.0.join(", "))
    }
}
impl std::ops::Deref for Names {
    type Target = Vec<String>;
    fn deref(&self) -> &Vec<String> {
        &self.0
    }
}
trait StrExt {
    fn shout(&self) -> String;
}
impl StrExt for str {
    // local trait on foreign type: allowed
    fn shout(&self) -> String {
        self.to_uppercase() + "!"
    }
}
fn q7_orphan_rule() {
    let n = Names(vec!["a".into(), "b".into()]);
    assert_eq!(n.to_string(), "[a, b]");
    assert_eq!(n.len(), 2); // Deref forwards Vec methods
    assert_eq!("hey".shout(), "HEY!");
    assert_eq!(
        size_of::<Names>(),
        size_of::<Vec<String>>(),
        "newtype is free"
    );
}

// ---------------------------------------------------------------------------
// Q8. blanket impls, default methods, supertraits
// ---------------------------------------------------------------------------
/// ANSWER: A blanket impl implements a trait for every type meeting a bound
/// (`impl<T: Display> Describe for T`; std does `impl<T: Display> ToString for T` and
/// `impl<T, U: From<T>> Into<U> for T`). Default methods supply behaviour in the trait that
/// implementors may override. A supertrait (`trait Pet: Animal + Display`) requires every implementor to
/// also implement the others and lets default methods call them; it is NOT inheritance of data.
/// Coherence forbids overlapping impls.
///
/// REALLY TESTING: how std's conversions work and trait composition vs inheritance.
/// WRONG: "supertraits are like class inheritance".
/// FOLLOW-UP: can you upcast `&dyn Pet` to `&dyn Animal`? Yes, trait upcasting is stable since 1.86.
trait Describe {
    fn describe(&self) -> String;
}
impl<T: Display> Describe for T {
    fn describe(&self) -> String {
        format!("<{self}>")
    }
}
trait Named {
    fn name(&self) -> String;
}
trait Pet: Named + Display {
    fn intro(&self) -> String {
        // default method using both supertraits
        format!("{} says {}", self.name(), self)
    }
}
struct Cat;
impl Named for Cat {
    fn name(&self) -> String {
        "cat".into()
    }
}
impl Display for Cat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "meow")
    }
}
impl Pet for Cat {}
fn q8_blanket_default_super() {
    assert_eq!(5.describe(), "<5>");
    assert_eq!("x".describe(), "<x>");
    assert_eq!(Cat.intro(), "cat says meow");
    let p: &dyn Pet = &Cat;
    let n: &dyn Named = p; // trait upcasting
    assert_eq!(n.name(), "cat");
}

// ---------------------------------------------------------------------------
// Q9. Fn / FnMut / FnOnce
// ---------------------------------------------------------------------------
/// ANSWER: The compiler implements the traits by HOW THE BODY USES CAPTURES. `Fn`: only reads
/// captures (callable many times through `&self`). `FnMut`: mutates captures (`&mut self`).
/// `FnOnce`: moves a capture out/consumes it (`self`). They form a hierarchy: `Fn: FnMut: FnOnce`, so
/// every closure is `FnOnce`, and an `Fn` closure can be passed where `FnMut`/`FnOnce` is expected.
/// `move` changes HOW captured (by value) not which trait: a `move` closure that only reads is
/// still `Fn`. Accept the weakest bound you need (`FnOnce` if you call once).
///
/// REALLY TESTING: the capture-mode vs trait distinction (most candidates conflate `move` with `FnOnce`).
/// WRONG: "move closures are FnOnce".
/// FOLLOW-UP: why can you not call an FnOnce twice? The first call consumes the closure (E0382).
fn call_fn(f: impl Fn() -> usize) -> usize {
    f() + f()
}
fn call_mut(mut f: impl FnMut() -> usize) -> usize {
    f() + f()
}
fn call_once(f: impl FnOnce() -> String) -> String {
    f()
}
fn q9_fn_traits() {
    let name = String::from("ab");
    let reads = || name.len(); // borrows: Fn
    assert_eq!(call_fn(reads), 4);
    assert_eq!(call_mut(reads), 4); // Fn is also FnMut
    assert_eq!(call_once(|| name.clone()), "ab"); // and FnOnce

    let mut count = 0;
    let bumps = || {
        count += 1;
        count
    }; // FnMut
    assert_eq!(call_mut(bumps), 3); // 1 + 2
    assert_eq!(count, 2);
    // call_fn(|| { count += 1; count })   // error[E0594]: cannot assign to `count`, as it is a captured variable in a `Fn` closure

    let owned = String::from("moved");
    let consumes = move || owned; // returns captured String by value: FnOnce only
    assert_eq!(call_once(consumes), "moved");
    // call_once(consumes);                 // error[E0382]: use of moved value: `consumes`

    let s = String::from("cap");
    let mv = move || s.len(); // `move` but only reads: still Fn
    assert_eq!(call_fn(mv), 6);
    // `fn` pointers implement all three:
    fn plain() -> usize {
        1
    }
    assert_eq!(call_fn(plain), 2);
}

// ---------------------------------------------------------------------------
// Q10. storing / returning closures
// ---------------------------------------------------------------------------
/// ANSWER: Every closure has its own anonymous type, so a collection of different closures needs
/// type erasure: `Vec<Box<dyn Fn(i32) -> i32 + Send + 'static>>`. `Send` lets it move to another
/// thread, `'static` (default for Box<dyn>) says it holds no short borrows. Return ONE closure with
/// `impl Fn(i32) -> i32` (static, no alloc; needs `move` when it captures locals, E0373 otherwise)
/// and several different ones with `Box<dyn Fn>`. `Box<dyn FnOnce()>` works directly since 1.35 (the
/// box is consumed by the call; before that you needed the `FnBox` workaround) which is how thread
/// pools store jobs.
///
/// REALLY TESTING: type erasure for callbacks, thread-pool job queues.
/// WRONG: "closures are function pointers" (only non-capturing ones coerce to `fn`).
/// FOLLOW-UP: when `FnMut` in a Box: `Box<dyn FnMut()>` needs a `mut` binding to call.
fn adder(n: i32) -> impl Fn(i32) -> i32 {
    move |x| x + n // FAILING without `move` (E0373): closure may outlive the current function, but it borrows `n`
}
fn op(kind: &str) -> Box<dyn Fn(i32) -> i32 + Send + 'static> {
    match kind {
        "double" => Box::new(|x| x * 2),
        "neg" => Box::new(|x| -x),
        _ => Box::new(|x| x),
    }
}
fn q10_storing_closures() {
    let add5 = adder(5);
    assert_eq!(add5(1), 6);
    let pipeline: Vec<Box<dyn Fn(i32) -> i32 + Send>> =
        vec![op("double"), op("neg"), Box::new(adder(100))];
    assert_eq!(pipeline.iter().fold(4, |acc, f| f(acc)), 92);
    // moved to another thread because of `Send`:
    let handle = std::thread::spawn(move || pipeline.iter().fold(1, |a, f| f(a)));
    assert_eq!(handle.join().unwrap(), 98);

    // Box<dyn FnOnce>: a job queue.
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let mut jobs: Vec<Box<dyn FnOnce() + Send>> = Vec::new();
    for i in 0..3 {
        let log = log.clone();
        let name = format!("job{i}");
        jobs.push(Box::new(move || log.lock().unwrap().push(name))); // moves `name` out: FnOnce
    }
    for j in jobs {
        j(); // consumes the box
    }
    assert_eq!(*log.lock().unwrap(), ["job0", "job1", "job2"]);

    let mut counter = 0;
    let mut tick: Box<dyn FnMut() -> i32> = Box::new(move || {
        counter += 1;
        counter
    });
    assert_eq!((tick(), tick()), (1, 2));
    // Only non-capturing closures coerce to fn pointers:
    let fp: fn(i32) -> i32 = |x| x + 1;
    assert_eq!(fp(1), 2);
}

fn main() {
    q6_assoc_vs_generic();
    println!("Q6: ok");
    q7_orphan_rule();
    println!("Q7: ok");
    q8_blanket_default_super();
    println!("Q8: ok");
    q9_fn_traits();
    println!("Q9: ok");
    q10_storing_closures();
    println!("Q10: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generic_trait_can_be_implemented_once_per_parameter() {
        let m = Meters(3);
        let as_u64: u64 = m.convert();
        let as_string: String = m.convert();
        assert_eq!(as_u64, 3);
        assert_eq!(as_string, "3m");
    }

    #[test]
    fn a_newtype_gets_display_and_derefs_to_the_inner_vec() {
        let n = Names(vec!["a".into(), "b".into()]);
        assert_eq!(n.to_string(), "[a, b]");
        assert_eq!(n.len(), 2, "Vec::len through Deref");
        assert_eq!("hi".shout(), "HI!");
    }

    #[test]
    fn boxed_and_returned_closures_keep_their_captures() {
        let add5 = adder(5);
        assert_eq!(add5(1), 6);
        let ops: Vec<_> = ["double", "neg", "other"].into_iter().map(op).collect();
        assert_eq!(ops.iter().map(|f| f(4)).collect::<Vec<_>>(), [8, -4, 4]);
    }
}
