//! RECIPE 5853 (interview): Unsafe Rust and memory layout questions: `Pin` and self-referential structs, zero-cost abstractions, Drop and leaks, statics and thread-locals, FFI, and data races.
//! LEVEL: advanced
//! Use in: interview preparation, auditing `unsafe` and FFI code, reasoning about leaks, globals and shared state.   Run: cargo run --release --example rust_unsafe_memory_layout_qa_pin_drop_ffi
//! COMMON USES: FFI bindings, embedded/no_std work, self-referential futures, global counters and thread-local caches, `Box::leak` for `'static` data.
#![allow(dead_code)]
//! Read: https://fasterthanli.me/articles/pin-and-suffering
//! Part 3 of 3 of the unsafe and memory layout questions. Before: rust_unsafe_memory_layout_qa_heap_strings_numbers.rs (Q6-Q11).
//!
//! QUESTION BANK
//! Q12. What problem does `Pin` solve for self-referential structs? [Hard] [asked: common]
//! Q13. Are abstractions really zero-cost? Monomorphisation bloat and `#[inline]`. [Medium] [asked: common]
//! Q14. `Drop`, `mem::forget`, `ManuallyDrop` and `Box::leak`: is leaking safe? [Medium] [asked: common]
//! Q15. `static` vs `const`; `static mut`; thread-local storage. [Medium] [asked: common]
//! Q16. How does FFI work (`extern "C"`, `CString`, callbacks)? [Medium] [asked: common]
//! Q17. Data race vs race condition: what does Rust actually prevent? [Hard] [asked: very common]

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::marker::PhantomPinned;
use std::mem::{self, ManuallyDrop, size_of};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;

// ---------------------------------------------------------------------------
// Q12. Pin and self-referential structs
// ---------------------------------------------------------------------------
/// ANSWER: A self-referential struct stores a pointer to its own field. Rust moves are `memcpy`s that do not update pointers, so
/// after a move the pointer would dangle. `Pin<P>` forbids getting `&mut T` (and therefore moving or `mem::swap`ping the pointee)
/// when `T: !Unpin`; `PhantomPinned` makes a type `!Unpin`. Heap-pin with `Box::pin` (the Box can be moved around, the heap value
/// never moves) or stack-pin with `pin!`. Creating the internal pointer needs `unsafe` (`get_unchecked_mut`) with the promise not to
/// move the value afterwards. This is exactly what async state machines rely on (see the async QA file).
///
/// REALLY TESTING: the reason Pin exists, with a concrete example.
/// WRONG: "Pin makes memory immovable at the OS level" / "Pin is only for async".
/// FOLLOW-UP: why is every ordinary struct fine to move? No internal pointers into itself.
struct P<T>(std::marker::PhantomData<T>);
trait NotUnpin {
    const UNPIN: bool = false;
}
impl<T> NotUnpin for P<T> {}
impl<T: Unpin> P<T> {
    const UNPIN: bool = true;
}
struct SelfRef {
    data: String,
    ptr: *const String, // points at `data` once pinned
    _pin: PhantomPinned,
}
impl SelfRef {
    fn new(s: &str) -> Pin<Box<SelfRef>> {
        let mut b = Box::pin(SelfRef {
            data: s.to_string(),
            ptr: std::ptr::null(),
            _pin: PhantomPinned,
        });
        let p: *const String = &b.data;
        // SAFETY: we only write the `ptr` field, and we never move the value out of the pinned box.
        unsafe { b.as_mut().get_unchecked_mut().ptr = p };
        b
    }
    fn data_via_ptr(&self) -> &str {
        // SAFETY: `ptr` was set to the address of `self.data` after pinning; the value cannot move while pinned.
        unsafe { &*self.ptr }
    }
}
#[allow(clippy::assertions_on_constants)] // the constants are what the question checks
fn q12_pin_self_referential() {
    let a = SelfRef::new("hello");
    assert_eq!(a.data_via_ptr(), "hello");
    // Moving the *Pin<Box>* (a pointer) around is fine: the pointee stays put.
    let holder = vec![a];
    let a = holder.into_iter().next().unwrap();
    assert_eq!(a.data_via_ptr(), "hello");
    assert!(
        std::ptr::eq(a.ptr, &a.data),
        "self-pointer still points at the field"
    );
    // FAILING (E0133/E0596 style): you cannot get `&mut SelfRef` from `Pin<Box<SelfRef>>` safely
    //   let r: &mut SelfRef = a.as_mut().get_mut();   // error[E0277]: `PhantomPinned` cannot be unpinned
    //   mem::swap(&mut *a1, &mut *a2);                // would move the data and leave both pointers dangling
    assert!(!P::<SelfRef>::UNPIN && P::<String>::UNPIN);
}
// ---------------------------------------------------------------------------
// Q13. zero-cost abstractions, monomorphisation, inline
// ---------------------------------------------------------------------------
/// ANSWER: "Zero-cost" means high-level constructs (iterators, closures, generics, newtypes, Option) compile to the code you would
/// have written by hand; you pay only for what you use. The price shows up elsewhere: MONOMORPHISATION generates one copy of a generic
/// function per concrete type, so code size and compile time grow (`Vec<u8>`, `Vec<String>`, `Vec<Foo>` are three copies of push/grow...);
/// mitigations: a thin generic wrapper over a non-generic inner function, `dyn Trait` at cold boundaries, `-C opt-level=s`, LTO.
/// `#[inline]` is a HINT enabling cross-crate inlining of small functions (generic functions are already available to inline);
/// `#[inline(always)]` forces it, `#[inline(never)]` forbids it (benchmarks, keeping stack frames). Inlining is not free: it can bloat.
///
/// REALLY TESTING: balanced view (zero runtime cost, nonzero compile-time/binary-size cost).
/// WRONG: "zero-cost means free" / "inline always makes code faster".
/// FOLLOW-UP: how to see the bloat? `cargo bloat`, `cargo llvm-lines`.
fn generic_sum<T: Copy + std::ops::Add<Output = T> + Default>(xs: &[T]) -> T {
    let mut acc = T::default();
    for &x in xs {
        acc = acc + x;
    }
    acc
}
fn name_of<T>(_: &T) -> &'static str {
    std::any::type_name::<T>()
}
#[inline(never)]
fn not_inlined(x: u32) -> u32 {
    x.wrapping_mul(3)
}
#[inline(always)]
fn always_inlined(x: u32) -> u32 {
    x.wrapping_mul(3)
}
struct UserId(u32); // newtype: no runtime cost
fn q13_zero_cost() {
    assert_eq!(generic_sum(&[1u32, 2, 3]), 6);
    assert_eq!(generic_sum(&[0.5f64, 0.25]), 0.75);
    // Distinct instantiations exist as distinct functions:
    let a = generic_sum::<u32> as fn(&[u32]) -> u32 as usize;
    let b = generic_sum::<u64> as fn(&[u64]) -> u64 as usize;
    assert_ne!(a, b);
    assert_eq!(name_of(&1u8), "u8");
    assert_eq!(name_of(&"x"), "&str");
    // Newtypes and Option<&T> are free:
    assert_eq!(size_of::<UserId>(), size_of::<u32>());
    assert_eq!(size_of::<Option<&u32>>(), size_of::<&u32>());
    assert_eq!(not_inlined(5), always_inlined(5));
    // A closure is a zero-sized type when it captures nothing, its call is static:
    let f = |x: u32| x + 1;
    assert_eq!(size_of_val(&f), 0);
    let k = 7;
    let g = move |x: u32| x + k;
    assert_eq!(size_of_val(&g), 4, "captured state is just a field");
    // Thin generic wrapper pattern to limit bloat: one non-generic body shared by all T: AsRef<[u8]>.
    fn count_zeros<T: AsRef<[u8]>>(t: T) -> usize {
        fn inner(b: &[u8]) -> usize {
            b.iter().filter(|x| **x == 0).count()
        }
        inner(t.as_ref())
    }
    assert_eq!(count_zeros(vec![0u8, 1, 0]) + count_zeros([0u8; 2]), 4);
}

// ---------------------------------------------------------------------------
// Q14. Drop, forget, leak
// ---------------------------------------------------------------------------
/// ANSWER: `Drop::drop` runs when an owned value goes out of scope (RAII). Leaking is SAFE: `mem::forget(x)` takes ownership and never
/// runs the destructor; `Rc` cycles, `Box::leak`, `ManuallyDrop`, thread panics in detached threads can all skip Drop. Rust only guarantees
/// memory safety, not that destructors run, so unsafe code must not rely on Drop for SAFETY (the "leakpocalypse" resolved `thread::scoped`
/// by removing it). `ManuallyDrop<T>` suppresses automatic drop and you call `ManuallyDrop::drop` yourself. `Box::leak` gives
/// `&'static mut T` (useful for process-lifetime config). You cannot call `x.drop()` explicitly (E0040): use `drop(x)`.
///
/// REALLY TESTING: "memory safety != no leaks" and RAII limits.
/// WRONG: "forget is unsafe" (it is a safe function) or "Drop always runs".
/// FOLLOW-UP: what is skipped on `process::exit` or `panic = "abort"`? All destructors.
struct Noisy<'a>(&'a Cell<u32>);
impl Drop for Noisy<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}
fn q14_drop_forget_leak() {
    let drops = Cell::new(0);
    {
        let _n = Noisy(&drops);
    }
    assert_eq!(drops.get(), 1, "dropped at scope end");
    mem::forget(Noisy(&drops));
    assert_eq!(
        drops.get(),
        1,
        "forget skipped the destructor (and is a safe function)"
    );
    drop(Noisy(&drops));
    assert_eq!(drops.get(), 2);
    let md = ManuallyDrop::new(Noisy(&drops));
    assert_eq!(drops.get(), 2, "ManuallyDrop does not drop automatically");
    let mut md = md;
    // SAFETY: `md` is dropped exactly once here and never used afterwards.
    unsafe { ManuallyDrop::drop(&mut md) };
    assert_eq!(drops.get(), 3);
    // FAILING (E0040): let n = Noisy(&drops); n.drop();   // explicit destructor calls not allowed

    let leaked: &'static mut String = Box::leak(Box::new(String::from("lives until exit")));
    leaked.push('!');
    assert_eq!(leaked, "lives until exit!");
    // into_raw/from_raw round trip: ownership leaves the Box and must come back exactly once.
    let raw = Box::into_raw(Box::new(5u32));
    // SAFETY: `raw` came from Box::into_raw just above and is reclaimed only once.
    let back = unsafe { Box::from_raw(raw) };
    assert_eq!(*back, 5);
    // Moving out of a Drop type's field is forbidden (E0509): struct has Drop => fields cannot be moved out individually.
}

// ---------------------------------------------------------------------------
// Q15. static vs const, thread_local
// ---------------------------------------------------------------------------
/// ANSWER: `const` is a compile-time VALUE that is inlined (copied) at every use: it has no fixed address, each use creates a fresh
/// instance. `static` is ONE memory location with a single address for the whole program, `'static` lifetime; its initialiser must be
/// const-evaluable and the type must be `Sync` (shared across threads). Mutation requires interior mutability (`AtomicUsize`,
/// `Mutex` via `LazyLock`/`OnceLock`) or `static mut`, which is `unsafe`, easy to get UB with (data races; references to it are denied in
/// edition 2024) and best avoided. `thread_local!` gives each thread its own lazily-initialised copy accessed with `.with(..)`
/// (no `Sync` requirement). Use `const` for constants and array sizes, `static` for global state/large read-only tables.
///
/// REALLY TESTING: address identity and the interior-mutability trap with `const`.
/// WRONG: "const and static are the same, one is just immutable".
/// FOLLOW-UP: why does `const COUNTER: AtomicUsize` silently misbehave? Each use is a NEW atomic (clippy: declare_interior_mutable_const).
const LIMIT: u32 = 10;
static NAME: &str = "global";
static HITS: AtomicUsize = AtomicUsize::new(0);
#[allow(clippy::declare_interior_mutable_const)] // the trap the question demonstrates
const BAD_COUNTER: AtomicUsize = AtomicUsize::new(0);
static CONFIG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
thread_local! {
    static LOCAL: Cell<u32> = const { Cell::new(0) };
}
#[allow(const_item_interior_mutations, clippy::borrow_interior_mutable_const)] // rustc warns about exactly the trap we demonstrate
fn q15_static_const_tls() {
    assert_eq!(LIMIT + 1, 11);
    // static: one address
    let a1 = &HITS as *const AtomicUsize;
    let a2 = &HITS as *const AtomicUsize;
    assert_eq!(a1, a2);
    HITS.fetch_add(1, Ordering::SeqCst);
    HITS.fetch_add(1, Ordering::SeqCst);
    assert_eq!(HITS.load(Ordering::SeqCst), 2);
    // const with interior mutability: every use is a fresh value => the "counter" never counts
    assert_eq!(BAD_COUNTER.fetch_add(1, Ordering::SeqCst), 0);
    assert_eq!(
        BAD_COUNTER.fetch_add(1, Ordering::SeqCst),
        0,
        "a brand-new atomic each time"
    );
    assert_eq!(NAME, "global");
    // static initialised once at runtime:
    assert_eq!(CONFIG.get_or_init(|| "cfg".to_string()), "cfg");
    assert_eq!(CONFIG.get_or_init(|| "other".to_string()), "cfg");
    // FAILING (E0277): static S: std::cell::Cell<i32> = std::cell::Cell::new(0);   // `Cell<i32>` cannot be shared between threads safely
    // thread_local: each thread has its own copy
    LOCAL.with(|c| c.set(5));
    let other = thread::spawn(|| {
        LOCAL.with(|c| {
            assert_eq!(c.get(), 0, "fresh copy in the new thread");
            c.set(99);
        });
        LOCAL.with(|c| c.get())
    })
    .join()
    .unwrap();
    assert_eq!(other, 99);
    assert_eq!(LOCAL.with(|c| c.get()), 5, "our copy is untouched");
}

// ---------------------------------------------------------------------------
// Q16. FFI
// ---------------------------------------------------------------------------
unsafe extern "C" {
    safe fn abs(x: c_int) -> c_int;
    unsafe fn strlen(s: *const c_char) -> usize;
    unsafe fn qsort(
        base: *mut c_void,
        n: usize,
        size: usize,
        cmp: extern "C" fn(*const c_void, *const c_void) -> c_int,
    );
}
extern "C" fn cmp_i32(a: *const c_void, b: *const c_void) -> c_int {
    // SAFETY: qsort passes pointers to elements of the i32 array we handed it; they are valid and aligned.
    let (a, b) = unsafe { (*(a as *const i32), *(b as *const i32)) };
    a.cmp(&b) as c_int
}
#[unsafe(no_mangle)]
pub extern "C" fn rust_add(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}
/// ANSWER: FFI uses the C ABI. Declare foreign functions in an `unsafe extern "C" { ... }` block (edition 2024; items may be marked
/// `safe fn` or `unsafe fn`); calling an `unsafe` one needs `unsafe` because the compiler cannot check the C side. Types must be
/// `#[repr(C)]`/primitives. Strings: Rust `&str` is not NUL-terminated, so build a `CString` (fails on interior NUL) and pass
/// `.as_ptr()`; read C strings with `CStr::from_ptr` (unsafe, must be NUL-terminated and valid). Export Rust to C with
/// `#[unsafe(no_mangle)] pub extern "C" fn`. Never let a Rust panic unwind across the boundary (UB; use `catch_unwind` or
/// `extern "C-unwind"`). Ownership must be explicit: whoever allocates frees (`CString::into_raw` / `from_raw`).
///
/// REALLY TESTING: ABI, string handling, ownership across the boundary.
/// WRONG: "just pass `String::as_ptr()` to C" (no NUL terminator).
/// FOLLOW-UP: tools: bindgen (C -> Rust), cbindgen (Rust -> C), `cc` crate for building C in build.rs.
#[allow(clippy::manual_c_str_literals)] // `from_bytes_with_nul` is the API the question shows; `c"abc"` is the modern spelling
fn q16_ffi() {
    assert_eq!(abs(-5), 5); // declared `safe`: no unsafe needed
    let c = CString::new("hello").unwrap();
    // SAFETY: `c` is a valid NUL-terminated string that outlives the call.
    assert_eq!(unsafe { strlen(c.as_ptr()) }, 5);
    assert!(CString::new("a\0b").is_err(), "interior NUL is rejected");
    let owned = CStr::from_bytes_with_nul(b"abc\0").unwrap();
    assert_eq!(owned.to_str().unwrap(), "abc");
    assert_eq!(c.as_bytes_with_nul().len(), 6);
    let mut v = [5i32, 1, 4, 2, 3];
    // SAFETY: base/size/n describe exactly `v`; the callback only reads two i32 elements.
    unsafe {
        qsort(
            v.as_mut_ptr() as *mut c_void,
            v.len(),
            size_of::<i32>(),
            cmp_i32,
        )
    };
    assert_eq!(v, [1, 2, 3, 4, 5]);
    assert_eq!(rust_add(i32::MAX, 1), i32::MIN);
    // Ownership across the boundary: into_raw gives C a pointer; from_raw takes it back to free it.
    let raw = CString::new("handoff").unwrap().into_raw();
    // SAFETY: `raw` came from CString::into_raw and has not been freed or modified by C.
    let back = unsafe { CString::from_raw(raw) };
    assert_eq!(back.to_str().unwrap(), "handoff");
}

// ---------------------------------------------------------------------------
// Q17. data race vs race condition
// ---------------------------------------------------------------------------
/// ANSWER: A DATA RACE is two threads accessing the same memory concurrently, at least one writing, with no synchronisation: UB in
/// Rust/C++. Safe Rust makes data races IMPOSSIBLE (via `Send`/`Sync` plus the aliasing rules). A RACE CONDITION is a logic bug where the result
/// depends on timing/interleaving of operations; Rust does NOT prevent it. Example: `let v = x.load(); x.store(v + 1)` with atomics has
/// no data race (every access is atomic) but loses updates because the read-modify-write is not one atomic step. Fixes: `fetch_add`,
/// `compare_exchange` loops, or a Mutex covering the whole check-then-act. Other logical races: TOCTOU on files, deadlocks, lock-ordering.
///
/// REALLY TESTING: precise vocabulary, and the limits of Rust's guarantees.
/// WRONG: "Rust prevents all race conditions" / "atomics are always correct".
/// FOLLOW-UP: what does `Ordering::Relaxed` guarantee? Atomicity only, no ordering with other memory ops.
fn q17_data_race_vs_race_condition() {
    // Deterministic lost update: both threads read before either writes (the barrier forces the interleaving).
    let x = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(2));
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let (x, barrier) = (x.clone(), barrier.clone());
            thread::spawn(move || {
                let v = x.load(Ordering::SeqCst); // atomic read
                barrier.wait(); // both threads have now read 0
                x.store(v + 1, Ordering::SeqCst); // atomic write of a stale value
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(
        x.load(Ordering::SeqCst),
        1,
        "two increments, one lost: a race CONDITION without any data race"
    );

    // Fix: one atomic read-modify-write.
    let y = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let y = y.clone();
            thread::spawn(move || {
                y.fetch_add(1, Ordering::SeqCst);
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(y.load(Ordering::SeqCst), 2);

    // The data race itself is rejected at compile time:
    //   let mut n = 0;
    //   thread::scope(|s| { s.spawn(|| n += 1); s.spawn(|| n += 1); });
    //   error[E0499]: cannot borrow `n` as mutable more than once at a time
    // and `Rc`/`Cell` across threads fail with E0277 (not Send / not Sync).
}

fn main() {
    q12_pin_self_referential();
    println!("Q12: ok");
    q13_zero_cost();
    println!("Q13: ok");
    q14_drop_forget_leak();
    println!("Q14: ok");
    q15_static_const_tls();
    println!("Q15: ok");
    q16_ffi();
    println!("Q16: ok");
    q17_data_race_vs_race_condition();
    println!("Q17: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_self_reference_survives_moving_the_box() {
        let a = SelfRef::new("hello");
        let moved = a; // moves the Box pointer, not the pinned value
        assert_eq!(moved.data_via_ptr(), "hello");
    }

    #[test]
    fn forget_skips_drop_and_manually_drop_waits_for_you() {
        let drops = Cell::new(0);
        mem::forget(Noisy(&drops));
        assert_eq!(drops.get(), 0);
        let mut m = ManuallyDrop::new(Noisy(&drops));
        assert_eq!(drops.get(), 0);
        // SAFETY: `m` is dropped once and never used again.
        unsafe { ManuallyDrop::drop(&mut m) };
        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn the_c_comparator_orders_like_rust() {
        let (a, b) = (3i32, 5i32);
        let cmp = |x: &i32, y: &i32| cmp_i32((x as *const i32).cast(), (y as *const i32).cast());
        assert!(cmp(&a, &b) < 0 && cmp(&b, &a) > 0 && cmp(&a, &a) == 0);
        assert_eq!(
            rust_add(i32::MAX, 1),
            i32::MIN,
            "the exported function wraps"
        );
    }
}
