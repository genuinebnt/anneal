//! RECIPE 5851 (interview): Traits and generics questions: operator overloading, equality and ordering, Default/From/TryFrom, AsRef vs Borrow vs Deref, `?Sized`, `dyn Any` and the marker traits.
//! LEVEL: advanced
//! Use in: interview preparation, designing conversion and comparison APIs, explaining E0277 errors (`f64: Ord`, unsized `str`).   Run: cargo run --release --example rust_traits_generics_dispatch_qa_std_traits
//! COMMON USES: operator-overloaded numeric types, error and conversion plumbing, map lookups by borrowed keys, type-erased plugin state.
#![allow(dead_code)]
//! Read: https://codeforgeek.com/rust-interview-questions/ and https://github.com/devinterview-io/rust-interview-questions
//! Part 3 of 3 of the traits and generics questions. Before: rust_traits_generics_dispatch_qa_assoc_types_and_closures.rs (Q6-Q10).
//!
//! QUESTION BANK
//! Q11. How does operator overloading work? [Easy] [asked: common]
//! Q12. PartialEq vs Eq vs PartialOrd vs Ord: why is f64 not Ord? Derive vs manual. [Medium] [asked: very common]
//! Q13. Default, From/Into and TryFrom: how do they relate? [Easy] [asked: common]
//! Q14. AsRef vs Borrow vs Deref: what is the difference? [Hard] [asked: occasional]
//! Q15. What are `Sized` and `?Sized`? [Hard] [asked: common]
//! Q16. How does `dyn Any` downcasting work? [Medium] [asked: occasional]
//! Q17. What are marker traits (Copy, Send, Sync, Unpin)? [Medium] [asked: common]

use std::any::Any;
use std::borrow::Borrow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Debug;
use std::marker::{PhantomData, PhantomPinned};
use std::mem::{size_of, size_of_val};
use std::ops::{Add, AddAssign, Index, Mul, Neg};

// ---------------------------------------------------------------------------
// Q11. operator overloading
// ---------------------------------------------------------------------------
/// ANSWER: Operators are sugar for traits in `std::ops`: `a + b` is `Add::add(a, b)`, `-a` is `Neg`,
/// `a += b` is `AddAssign`, `a[i]` is `Index`, `*` is `Mul`. Implement them on your own types (orphan rule
/// applies: `impl Mul<V2> for f64` is legal because V2 is local, `impl Add for Vec<i32>` is not). `Output`
/// is an associated type so `Vector * f64` may return a different type. `==` and `<` are
/// `PartialEq`/`PartialOrd`, not `std::ops`. Operators take operands BY VALUE, so implement them for `&T`
/// too (or make T `Copy`) to avoid moving the operands.
///
/// REALLY TESTING: whether you know the trait mapping and the by-value consequence.
/// WRONG: "Rust has no operator overloading".
/// FOLLOW-UP: `&a + &b`: implement `Add for &V`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct V2 {
    x: f64,
    y: f64,
}
impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        V2 {
            x: self.x + o.x,
            y: self.y + o.y,
        }
    }
}
impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        V2 {
            x: self.x * k,
            y: self.y * k,
        }
    }
}
impl Mul<V2> for f64 {
    // legal: V2 is a local type parameter
    type Output = V2;
    fn mul(self, v: V2) -> V2 {
        v * self
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        V2 {
            x: -self.x,
            y: -self.y,
        }
    }
}
impl AddAssign for V2 {
    fn add_assign(&mut self, o: V2) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl<'a> Add<&'a V2> for &'a V2 {
    type Output = V2;
    fn add(self, o: &V2) -> V2 {
        *self + *o
    }
}
struct Grid(Vec<i32>);
impl Index<usize> for Grid {
    type Output = i32;
    fn index(&self, i: usize) -> &i32 {
        &self.0[i]
    }
}
#[allow(clippy::op_ref)] // `&a + &b` is on purpose: it calls the impl for references
fn q11_operators() {
    let a = V2 { x: 1.0, y: 2.0 };
    let b = V2 { x: 3.0, y: 4.0 };
    assert_eq!(a + b, V2 { x: 4.0, y: 6.0 });
    assert_eq!(a * 2.0, 2.0 * a);
    assert_eq!(-a, V2 { x: -1.0, y: -2.0 });
    let mut c = a;
    c += b;
    assert_eq!(c, a + b);
    assert_eq!(&a + &b, c);
    assert_eq!(Grid(vec![5, 6])[1], 6);
    // For non-Copy operands `a + b` moves them: String + &str consumes the left side.
    let s = String::from("a");
    let t = s + "b";
    assert_eq!(t, "ab");
    // String + String is E0308 (needs &str): `t + t2` -> `t + &t2`
}

// ---------------------------------------------------------------------------
// Q12. equality and ordering
// ---------------------------------------------------------------------------
/// ANSWER: `PartialEq` is `==` that may not be reflexive; `Eq` is a marker promising `a == a` (full
/// equivalence). `PartialOrd` gives `partial_cmp -> Option<Ordering>` (some pairs incomparable);
/// `Ord` demands a total order (`cmp -> Ordering`) consistent with `Eq`. `f64` has NaN (`NaN != NaN`,
/// `partial_cmp` is None), so it is `PartialEq + PartialOrd` only: not `Eq`/`Ord`/`Hash`, hence it cannot be a
/// `HashMap` key, be `sort()`ed or live in a `BTreeSet`. Use `sort_by(f64::total_cmp)`, `partial_cmp().unwrap()`
/// or a wrapper. `derive` compares FIELD BY FIELD in declaration order (lexicographic); implement manually
/// for custom keys. `Ord`, `PartialOrd`, `Eq`, `PartialEq` and `Hash` must agree.
///
/// REALLY TESTING: why floats are special, and the derive semantics.
/// WRONG: "f64 is not Ord because of rounding" (it is NaN).
/// FOLLOW-UP: how do you get a min-heap from `BinaryHeap`? `Reverse<T>` or a reversed `Ord`.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct Version {
    major: u32,
    minor: u32,
} // derive: compares major, then minor
#[derive(Debug, PartialEq, Eq)]
struct ByLen(String);
impl PartialOrd for ByLen {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for ByLen {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.len().cmp(&o.0.len()).then_with(|| self.0.cmp(&o.0)) // consistent with Eq
    }
}
#[allow(clippy::eq_op, clippy::neg_cmp_op_on_partial_ord)] // NaN compared with itself is the point
fn q12_eq_ord() {
    let nan = f64::NAN;
    assert!(nan != nan);
    assert_eq!(nan.partial_cmp(&1.0), None);
    assert!(!(nan < 1.0) && !(nan > 1.0) && !(nan == 1.0));
    // FAILING (E0277): let mut v = vec![2.0, 1.0]; v.sort();    // `f64: Ord` is not satisfied
    // FAILING (E0599): let m: HashMap<f64, u8> = HashMap::new(); m.insert(1.0, 1);   // insert exists but `f64: Eq + Hash` is not satisfied
    let mut v = [2.5, -1.0, 9.0, f64::NAN, 0.0];
    v.sort_by(f64::total_cmp); // total order: NaN sorts last
    assert_eq!(&v[..4], [-1.0, 0.0, 2.5, 9.0]);
    assert!(v[4].is_nan());
    let mut w = [3.0, 1.0, 2.0];
    w.sort_by(|a, b| a.partial_cmp(b).unwrap()); // fine when NaN is excluded
    assert_eq!(w, [1.0, 2.0, 3.0]);

    assert!(Version { major: 1, minor: 9 } < Version { major: 2, minor: 0 });
    assert_eq!(
        Version { major: 1, minor: 2 }.cmp(&Version { major: 1, minor: 2 }),
        Ordering::Equal
    );
    let set: BTreeSet<ByLen> = ["ccc", "a", "bb", "aa"]
        .iter()
        .map(|s| ByLen(s.to_string()))
        .collect();
    assert_eq!(
        set.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(),
        ["a", "aa", "bb", "ccc"]
    );
    assert_eq!(
        Version { major: 1, minor: 0 }
            .max(Version { major: 0, minor: 9 })
            .major,
        1
    );
}

// ---------------------------------------------------------------------------
// Q13. Default / From / Into / TryFrom
// ---------------------------------------------------------------------------
/// ANSWER: `Default::default()` builds a "zero/empty" value (derive when every field is Default;
/// combine with struct-update syntax `..Default::default()`). `From<T> for U` is the infallible
/// conversion; implement `From`, and `Into<U> for T` comes for free through a blanket impl (so accept
/// `impl Into<String>` in parameters, implement `From`, never implement `Into` by hand). `TryFrom`/`TryInto` are
/// the fallible versions returning `Result<_, Self::Error>`. `?` uses `From` to convert error types.
///
/// REALLY TESTING: idiomatic conversions, `From` vs `Into` direction.
/// WRONG: "implement Into for your type" (implement From).
/// FOLLOW-UP: `as` vs `try_from` for integer narrowing (as truncates silently).
#[derive(Debug, Default, PartialEq)]
struct Config {
    name: String,
    retries: u32,
    verbose: bool,
}
struct Celsius(f64);
struct Fahrenheit(f64);
impl From<Celsius> for Fahrenheit {
    fn from(c: Celsius) -> Self {
        Fahrenheit(c.0 * 9.0 / 5.0 + 32.0)
    }
}
#[derive(Debug, PartialEq)]
struct Even(u32);
impl TryFrom<u32> for Even {
    type Error = String;
    fn try_from(n: u32) -> Result<Self, String> {
        if n.is_multiple_of(2) {
            Ok(Even(n))
        } else {
            Err(format!("{n} is odd"))
        }
    }
}
fn greet(name: impl Into<String>) -> String {
    let n: String = name.into();
    format!("hi {n}")
}
#[allow(clippy::bool_assert_comparison)] // the assert reads as the question asks it
fn q13_default_from_into() {
    let c = Config {
        retries: 3,
        ..Default::default()
    };
    assert_eq!(
        c,
        Config {
            name: String::new(),
            retries: 3,
            verbose: false
        }
    );
    let f: Fahrenheit = Celsius(100.0).into(); // Into from the blanket impl
    assert_eq!(f.0, 212.0);
    assert_eq!(Even::try_from(4), Ok(Even(4)));
    let e: Result<Even, _> = 5u32.try_into();
    assert_eq!(e, Err("5 is odd".to_string()));
    assert_eq!(greet("a"), "hi a");
    assert_eq!(greet(String::from("b")), "hi b");
    assert_eq!(u8::try_from(300i32).is_err(), true);
    assert_eq!(300i32 as u8, 44, "`as` silently truncates");
    assert_eq!(i64::from(7i32), 7); // lossless widening via From
}

// ---------------------------------------------------------------------------
// Q14. AsRef / Borrow / Deref
// ---------------------------------------------------------------------------
/// ANSWER: `AsRef<T>` is a cheap reference-to-reference conversion for generic APIs (`fn f(p: impl
/// AsRef<Path>)` accepts &str, String, PathBuf). `Borrow<T>` is stricter: the borrowed form must hash
/// and compare IDENTICALLY to the owned form, which is what lets `HashMap<String, V>::get(&str)` work.
/// `Deref` is the smart-pointer trait that powers auto-deref and deref coercion (`&String -> &str`,
/// `&Box<T> -> &T`) and the `*` operator. Do not use `Deref` to emulate inheritance.
///
/// REALLY TESTING: why `map.get("literal")` works with String keys.
/// WRONG: "AsRef and Borrow are the same" (Borrow has the Eq/Hash consistency contract).
/// FOLLOW-UP: why does `HashMap<String, V>::get` take `&Q where String: Borrow<Q>`?
fn total_len<S: AsRef<str>>(items: &[S]) -> usize {
    items.iter().map(|s| s.as_ref().len()).sum()
}
fn lookup<K, Q>(m: &HashMap<K, i32>, k: &Q) -> Option<i32>
where
    K: Borrow<Q> + std::hash::Hash + Eq,
    Q: std::hash::Hash + Eq + ?Sized,
{
    m.get(k).copied()
}
fn q14_asref_borrow_deref() {
    assert_eq!(total_len(&["a", "bc"]), 3);
    assert_eq!(total_len(&[String::from("abc")]), 3);
    let mut m: HashMap<String, i32> = HashMap::new();
    m.insert("key".to_string(), 7);
    assert_eq!(m.get("key"), Some(&7)); // &str lookup, no allocation of a String
    assert_eq!(lookup(&m, "key"), Some(7));
    // Deref coercion chain: &Box<String> -> &String -> &str
    let b = Box::new(String::from("deref"));
    fn len(s: &str) -> usize {
        s.len()
    }
    assert_eq!(len(&b), 5);
    let path_like: &std::path::Path = "a/b".as_ref();
    assert_eq!(path_like.components().count(), 2);
}

// ---------------------------------------------------------------------------
// Q15. Sized / ?Sized
// ---------------------------------------------------------------------------
/// ANSWER: `Sized` means the size is known at compile time. Every generic parameter has an implicit
/// `T: Sized` bound because locals, arguments and returns need a fixed size. Dynamically sized types
/// (DSTs) are `str`, `[T]` and `dyn Trait`; they exist only behind a pointer (`&str`, `Box<[T]>`) that
/// carries the extra length/vtable (fat pointer). `T: ?Sized` relaxes the bound so a generic can accept
/// DSTs (as `&T`/`Box<T>`). `Box<dyn Trait>` works because `Box<T: ?Sized>`.
///
/// REALLY TESTING: understanding of fat pointers and the implicit bound.
/// WRONG: "str is a slice of Strings".
/// FOLLOW-UP: why can't you write `let s: str = *"abc";`? Unknown size (E0277).
fn describe_size<T: ?Sized + Debug>(t: &T) -> (String, usize) {
    (format!("{t:?}"), size_of_val(t))
}
fn q15_sized() {
    assert_eq!(describe_size("héllo"), ("\"héllo\"".to_string(), 6)); // str: size = byte length
    assert_eq!(
        describe_size(&[1u16, 2, 3][..]),
        ("[1, 2, 3]".to_string(), 6)
    );
    assert_eq!(describe_size(&7u64), ("7".to_string(), 8));
    let dynv: &dyn Debug = &5u8;
    assert_eq!(describe_size(dynv), ("5".to_string(), 1));
    // FAILING (E0277) without ?Sized:  fn bad<T: Debug>(t: &T) {}  bad("abc")  // `str` is not Sized
    assert_eq!(size_of::<&str>(), 2 * size_of::<usize>());
    assert_eq!(size_of::<&[u8]>(), 2 * size_of::<usize>());
    let boxed: Box<[i32]> = vec![1, 2, 3].into_boxed_slice();
    assert_eq!(size_of_val(&*boxed), 12);
}

// ---------------------------------------------------------------------------
// Q16. dyn Any
// ---------------------------------------------------------------------------
/// ANSWER: `Any` is implemented for every `'static` type and exposes `type_id()`. `&dyn Any` /
/// `Box<dyn Any>` erase the concrete type but let you test and recover it: `downcast_ref::<T>()`,
/// `downcast_mut`, `is::<T>()`, `Box<dyn Any>::downcast::<T>()` (returns the box back on failure).
/// Used for plugin registries, heterogeneous maps (type-map), and panic payloads. It is a last resort:
/// prefer enums or a trait with the needed methods because downcasting moves errors to runtime.
///
/// REALLY TESTING: dynamic typing escape hatch and its `'static` requirement.
/// WRONG: "Any works for non-'static types" / "Any can call methods of the type".
/// FOLLOW-UP: how does `catch_unwind` give you the panic message? `Box<dyn Any + Send>` downcast to `&str`/`String`.
fn q16_any() {
    let items: Vec<Box<dyn Any>> = vec![
        Box::new(5i32),
        Box::new(String::from("s")),
        Box::new(1.5f64),
    ];
    let mut ints = 0;
    let mut strs = 0;
    for it in &items {
        if let Some(i) = it.downcast_ref::<i32>() {
            ints += i;
        } else if it.is::<String>() {
            strs += 1;
        }
    }
    assert_eq!((ints, strs), (5, 1));
    let b: Box<dyn Any> = Box::new(String::from("own"));
    match b.downcast::<i32>() {
        Ok(_) => panic!("wrong type"),
        Err(b) => assert_eq!(*b.downcast::<String>().unwrap(), "own"),
    }
    assert_ne!(std::any::TypeId::of::<i32>(), std::any::TypeId::of::<u32>());
    // panic payloads are Box<dyn Any + Send>
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(|| panic!("payload text"));
    std::panic::set_hook(prev);
    let payload = r.unwrap_err();
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"payload text"));
}

// ---------------------------------------------------------------------------
// Q17. marker traits
// ---------------------------------------------------------------------------
/// ANSWER: Marker traits have no methods; they only record a property the compiler uses. `Copy`: bitwise
/// copy is a valid duplicate (requires Clone, no Drop). `Send`/`Sync`: thread-transfer / sharing (auto traits).
/// `Sized`: known size. `Unpin`: the type does not rely on its address staying fixed, so `Pin<&mut T>` can be
/// freely moved out (auto trait; `PhantomPinned` opts out; async state machines are `!Unpin`). `Eq` is a marker on
/// top of `PartialEq`. Auto traits are implemented automatically when all fields have them; `unsafe impl` to override.
///
/// REALLY TESTING: do you know that traits can carry guarantees without code.
/// WRONG: "Unpin means the type cannot be pinned".
/// FOLLOW-UP: why does `Pin<Box<T>>` give a stable address? The heap allocation never moves; `!Unpin` stops moving out.
struct P<T>(PhantomData<T>);
trait NotUnpin {
    const UNPIN: bool = false;
}
impl<T> NotUnpin for P<T> {}
impl<T: Unpin> P<T> {
    const UNPIN: bool = true;
}
trait NotCopy {
    const COPY: bool = false;
}
impl<T> NotCopy for P<T> {}
impl<T: Copy> P<T> {
    const COPY: bool = true;
}
#[allow(clippy::assertions_on_constants)] // the constants are what the question checks: the impl picked at compile time
fn q17_marker_traits() {
    assert!(P::<i32>::COPY && P::<&str>::COPY && P::<(u8, f32)>::COPY);
    assert!(!P::<String>::COPY && !P::<Vec<u8>>::COPY && !P::<&mut u8>::COPY);
    assert!(P::<String>::UNPIN && P::<Box<i32>>::UNPIN);
    assert!(!P::<PhantomPinned>::UNPIN);
    struct SelfRef {
        data: String,
        _pin: PhantomPinned,
    }
    assert!(
        !P::<SelfRef>::UNPIN,
        "one !Unpin field makes the struct !Unpin"
    );
    // Any async block is !Unpin: pin it before polling (see the async QA file).
    let fut = async { 1 };
    fn unpin_of<T>(_: &T) -> bool {
        P::<T>::UNPIN
    }
    assert!(!unpin_of(&fut));
    let pinned = Box::pin(fut);
    assert!(
        P::<std::pin::Pin<Box<()>>>::UNPIN,
        "Pin<Box<T>> is Unpin: the box pointer can move, the target cannot"
    );
    drop(pinned);
}

fn main() {
    q11_operators();
    println!("Q11: ok");
    q12_eq_ord();
    println!("Q12: ok");
    q13_default_from_into();
    println!("Q13: ok");
    q14_asref_borrow_deref();
    println!("Q14: ok");
    q15_sized();
    println!("Q15: ok");
    q16_any();
    println!("Q16: ok");
    q17_marker_traits();
    println!("Q17: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_multiplication_works_from_both_sides() {
        let v = V2 { x: 1.0, y: -2.0 };
        assert_eq!(v * 3.0, 3.0 * v);
        assert_eq!(-v + v, V2::default());
    }

    #[test]
    fn a_manual_ord_sorts_by_length_then_text() {
        let mut v = [ByLen("ccc".into()), ByLen("b".into()), ByLen("a".into())];
        v.sort();
        let got: Vec<&str> = v.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(got, ["a", "b", "ccc"]);
    }

    #[test]
    fn as_ref_and_borrow_accept_owned_and_borrowed_keys() {
        assert_eq!(total_len(&["ab", "c"]), 3);
        assert_eq!(total_len(&[String::from("abcd")]), 4);
        let m = HashMap::from([(String::from("k"), 1)]);
        assert_eq!(lookup(&m, "k"), Some(1), "a String key looked up by &str");
    }

    #[test]
    fn unsized_values_report_their_dynamic_size() {
        assert_eq!(describe_size("abc").1, 3);
        assert_eq!(describe_size(&[1u32, 2][..]).1, 8);
    }
}
