//! RECIPE 605 (interview): Unsafe Rust and memory layout questions: what `unsafe` permits, soundness, raw pointers and `MaybeUninit`, sizes, alignment and niches, and `repr`.
//! LEVEL: advanced
//! Use in: interview preparation, auditing `unsafe` blocks, reasoning about struct sizes, alignment and field order.   Run: cargo run --release --example rust_unsafe_memory_layout_qa
//! COMMON USES: safe abstractions over raw pointers, performance-critical containers, memory-mapped data, FFI struct layouts.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474457/rust-interview-questions-2025-ownership-borrowing-lifetimes-traits-async-await-error-handling-smart-pointers-concurrency/
//! Read: https://github.com/devinterview-io/rust-interview-questions and https://interviewing.io/rust-interview-questions
//! Part 1 of 3 of the unsafe and memory layout questions. Next: rust_unsafe_memory_layout_qa_heap_strings_numbers.rs (Q6-Q11).
//!
//! QUESTION BANK
//! Q1. What does `unsafe` actually permit, and what does it NOT change? [Medium] [asked: very common]
//! Q2. Safety contract vs soundness: what makes an unsafe abstraction sound? [Hard] [asked: common]
//! Q3. How do raw pointers and `MaybeUninit` work? [Hard] [asked: common]
//! Q4. What are the sizes and alignments of common types? What is a niche? [Medium] [asked: very common]
//! Q5. Does Rust reorder struct fields? `repr(C)`, `repr(transparent)`, `repr(packed)`, `repr(u8)`. [Hard] [asked: common]

use std::mem::{self, MaybeUninit, align_of, size_of};
use std::num::NonZeroU32;

// ---------------------------------------------------------------------------
// Q1. the five superpowers
// ---------------------------------------------------------------------------
/// ANSWER: `unsafe` unlocks exactly five operations the compiler cannot verify: (1) dereference a raw pointer,
/// (2) call an `unsafe fn` (including foreign functions), (3) access or modify a mutable `static`,
/// (4) implement an `unsafe trait` (Send, Sync, GlobalAlloc...), (5) access fields of a `union`. It does NOT turn off the
/// borrow checker, type checking or lifetime rules: references inside an `unsafe` block are still checked. It is a
/// promise by the programmer that the unchecked preconditions hold; violating them is undefined behaviour (UB).
/// Edition 2024 additionally requires `unsafe` for `extern` blocks and warns on unsafe ops inside `unsafe fn` bodies
/// without an inner block (`unsafe_op_in_unsafe_fn`).
///
/// REALLY TESTING: do you know the precise list and the "borrowck still applies" point.
/// WRONG: "unsafe disables all checks" / "unsafe code is inherently wrong".
/// FOLLOW-UP: name UB examples: data races, dangling/misaligned deref, invalid values (bool = 2), aliasing &mut.
static mut COUNTER: u32 = 0;
/// A type whose all-zero bit pattern is a valid value.
///
/// # Safety
/// Implement it only when every field may be all zeros (no references, no `NonZero`, no enums without a zero variant).
unsafe trait Zeroable {}
// SAFETY: u32 has no invalid bit patterns, all-zero is a valid value.
unsafe impl Zeroable for u32 {}
union IntOrFloat {
    i: u32,
    f: f32,
}
unsafe fn read_at(p: *const i32, i: usize) -> i32 {
    // SAFETY: the caller of `read_at` guarantees `p.add(i)` is in bounds and valid for reads.
    unsafe { *p.add(i) }
}
fn q1_five_superpowers() {
    let mut x = 5;
    let r1 = &raw const x; // creating a raw pointer is safe
    let r2 = &raw mut x;
    // (1) dereference raw pointers
    // SAFETY: both point to the live local `x`; no reference to `x` is used while we write through r2.
    unsafe {
        *r2 += 1;
        assert_eq!(*r1, 6);
    }
    // (2) call an unsafe fn
    let arr = [10, 20, 30];
    // SAFETY: index 2 < len 3 and `arr` outlives the call.
    assert_eq!(unsafe { read_at(arr.as_ptr(), 2) }, 30);
    // (3) mutable static
    // SAFETY: single-threaded access in this function; no references to the static are created.
    unsafe {
        COUNTER += 1;
        let seen = COUNTER; // copy out; never `&COUNTER` (denied in edition 2024)
        assert_eq!(seen, 1);
    }
    // (4) unsafe trait: implementing is the unsafe act (see `unsafe impl Zeroable` above)
    fn needs_zeroable<T: Zeroable>() {}
    needs_zeroable::<u32>();
    // (5) union field read
    let u = IntOrFloat { f: 1.0 };
    // SAFETY: every bit pattern of u32 is valid, so reinterpreting the f32 bits is fine.
    assert_eq!(unsafe { u.i }, 0x3f80_0000);

    // The borrow checker is STILL ON inside unsafe:
    //   let mut v = vec![1];
    //   unsafe { let a = &mut v; let b = &mut v; a.push(1); b.push(2); }   // error[E0499] even here
    // Only raw pointers escape the checker, which is exactly why they need `unsafe` to use.
}

// ---------------------------------------------------------------------------
// Q2. soundness
// ---------------------------------------------------------------------------
/// ANSWER: An `unsafe fn` documents a SAFETY CONTRACT (`# Safety` section) the caller must uphold. A SAFE function that
/// uses unsafe internally is SOUND only if NO safe caller, with any arguments, can trigger UB, so it must itself check
/// (or make impossible) every precondition; otherwise it is unsound even if "nobody calls it badly yet". The unsafe
/// block's `// SAFETY:` comment states why the preconditions hold HERE. Keep unsafe blocks tiny, wrap them in a module
/// whose invariants (private fields) cannot be broken from outside, and test with Miri/sanitizers. `Vec`, `RefCell`,
/// `Mutex`, `split_at_mut` are all safe APIs over unsafe internals.
///
/// REALLY TESTING: the "safe abstraction" mindset and the soundness vocabulary.
/// WRONG: "if it works in tests it is sound" (UB can appear to work).
/// FOLLOW-UP: what tool finds UB in tests? Miri (`cargo +nightly miri test`).
/// # Safety (for the unsafe variant): `i < v.len()`.
unsafe fn get_unchecked_u32(v: &[u32], i: usize) -> u32 {
    // SAFETY: caller contract.
    unsafe { *v.get_unchecked(i) }
}
// SOUND: validates before using unsafe.
fn get_pair(v: &[u32], i: usize) -> Option<(u32, u32)> {
    if v.len() >= 2 && i < v.len() - 1 {
        // SAFETY: i + 1 < len was just checked, so both indices are in bounds.
        unsafe { Some((get_unchecked_u32(v, i), get_unchecked_u32(v, i + 1))) }
    } else {
        None
    }
}
// UNSOUND (do not write): a safe signature with an unchecked precondition.
//   pub fn bad_get(v: &[u32], i: usize) -> u32 { unsafe { *v.get_unchecked(i) } }   // bad_get(&[], 5) is UB from safe code
// A tiny sound container: private invariant `len <= cap` protects the unsafe read.
struct Buf {
    data: Vec<MaybeUninit<u32>>,
    len: usize, // invariant: the first `len` slots are initialised
}
impl Buf {
    fn new(cap: usize) -> Self {
        Buf {
            data: (0..cap).map(|_| MaybeUninit::uninit()).collect(),
            len: 0,
        }
    }
    fn push(&mut self, v: u32) -> Result<(), u32> {
        if self.len == self.data.len() {
            return Err(v);
        }
        self.data[self.len].write(v);
        self.len += 1;
        Ok(())
    }
    fn get(&self, i: usize) -> Option<u32> {
        if i < self.len {
            // SAFETY: slots [0, len) are initialised by `push` and `len` is private.
            Some(unsafe { self.data[i].assume_init() })
        } else {
            None
        }
    }
}
fn q2_soundness() {
    assert_eq!(get_pair(&[1, 2, 3], 1), Some((2, 3)));
    assert_eq!(get_pair(&[1, 2, 3], 2), None);
    assert_eq!(get_pair(&[], 0), None);
    let mut b = Buf::new(2);
    assert_eq!((b.push(7), b.push(8), b.push(9)), (Ok(()), Ok(()), Err(9)));
    assert_eq!((b.get(0), b.get(1), b.get(2)), (Some(7), Some(8), None));
}

// ---------------------------------------------------------------------------
// Q3. raw pointers and MaybeUninit
// ---------------------------------------------------------------------------
/// ANSWER: `*const T`/`*mut T` are like C pointers: may be null, dangling, unaligned, aliased; creating and comparing them is safe,
/// DEREFERENCING is unsafe. They carry no lifetime, are `!Send/!Sync`, and support `add/offset/read/write/copy`. A deref is
/// valid only if the pointer is non-null, aligned, points to a live allocation of enough size and an initialised `T`
/// (for reads). `MaybeUninit<T>` is a wrapper for memory that is not yet a valid `T`; reading uninitialised memory as `T`
/// is UB even for integers, so `mem::uninitialized()` is deprecated. Use `MaybeUninit::uninit()`, `.write(v)`,
/// `.assume_init()` after full initialisation. Prefer safe tools (`array::from_fn`, `Vec::with_capacity`) when possible.
///
/// REALLY TESTING: what makes a pointer valid; why uninitialised integers are UB.
/// WRONG: "raw pointers are just addresses; deref of any address is fine".
/// FOLLOW-UP: `NonNull<T>`: non-null, covariant raw pointer used by Vec/Box internals.
fn q3_raw_pointers_maybeuninit() {
    let mut v = vec![1, 2, 3, 4];
    let p = v.as_mut_ptr();
    // SAFETY: p points to 4 initialised elements of a live Vec; we stay within bounds and do not use `v` meanwhile.
    unsafe {
        *p.add(1) = 20;
        p.add(3).write(40);
        assert_eq!(p.add(2).read(), 3);
        std::ptr::swap(p, p.add(3));
    }
    assert_eq!(v, [40, 20, 3, 1]);
    let null: *const i32 = std::ptr::null();
    assert!(null.is_null());
    assert_eq!(size_of::<*const u8>(), size_of::<usize>());
    assert_eq!(
        size_of::<*const [u8]>(),
        2 * size_of::<usize>(),
        "raw slice pointers are fat too"
    );

    // MaybeUninit: build an array element by element.
    let mut arr: [MaybeUninit<String>; 3] = [const { MaybeUninit::uninit() }; 3];
    for (i, slot) in arr.iter_mut().enumerate() {
        slot.write(format!("s{i}"));
    }
    // SAFETY: all three elements were initialised above; MaybeUninit<T> has the same layout as T.
    let arr: [String; 3] = unsafe { mem::transmute::<[MaybeUninit<String>; 3], [String; 3]>(arr) };
    assert_eq!(arr, ["s0", "s1", "s2"]);
    let safe: [String; 3] = std::array::from_fn(|i| format!("s{i}")); // safe alternative
    assert_eq!(arr, safe);
    let mut one = MaybeUninit::<u64>::uninit();
    one.write(9);
    // SAFETY: written just above.
    assert_eq!(unsafe { one.assume_init() }, 9);
    // let x: u32 = unsafe { MaybeUninit::uninit().assume_init() };   // UB: reading uninitialised memory
}

// ---------------------------------------------------------------------------
// Q4. sizes, alignment, niches
// ---------------------------------------------------------------------------
/// ANSWER: `size_of::<T>()` is a multiple of `align_of::<T>()`. On 64-bit: `u8/bool` 1, `u16` 2, `u32/char/f32` 4, `u64/f64/usize` 8,
/// `&T`/`Box<T>` 8, `&str`/`&[T]`/`Box<dyn Trait>`/`&dyn Trait` 16 (fat), `String`/`Vec<T>` 24 (ptr, cap, len), `()` and unit structs 0
/// (ZSTs). A NICHE is a bit pattern a type can never hold (null in references/Box, 0 in `NonZero*`, 2..255 in `bool`, invalid `char`s,
/// capacity limits in Vec); the compiler stores `None` in it, so `Option<Box<T>>`, `Option<&T>`, `Option<NonZeroU32>`,
/// `Option<bool>`, `Option<String>` cost no extra space, while `Option<u32>` needs a tag (8 bytes, alignment padding).
///
/// REALLY TESTING: mental model of memory cost; niche optimisation.
/// WRONG: "Option<T> always adds a byte".
/// FOLLOW-UP: what is `size_of::<Option<Option<bool>>>()`? 1: more niches remain (the compiler uses 2, 3...).
enum Three {
    A,
    B,
    C,
}
enum WithData {
    Small(u8),
    Big(u32),
}
fn q4_sizes_and_niches() {
    let w = size_of::<usize>();
    assert_eq!(w, 8, "this recipe assumes a 64-bit target");
    assert_eq!(
        (
            size_of::<u8>(),
            size_of::<u16>(),
            size_of::<u32>(),
            size_of::<u64>()
        ),
        (1, 2, 4, 8)
    );
    assert_eq!(
        (size_of::<bool>(), size_of::<char>(), size_of::<f64>()),
        (1, 4, 8)
    );
    assert_eq!(
        (
            size_of::<()>(),
            size_of::<[u8; 0]>(),
            size_of::<[(); 100]>()
        ),
        (0, 0, 0)
    );
    assert_eq!(
        (size_of::<&u8>(), size_of::<Box<u8>>(), size_of::<fn()>()),
        (8, 8, 8)
    );
    assert_eq!(
        (
            size_of::<&str>(),
            size_of::<&[u8]>(),
            size_of::<&dyn std::fmt::Debug>()
        ),
        (16, 16, 16)
    );
    assert_eq!(
        (
            size_of::<String>(),
            size_of::<Vec<u8>>(),
            size_of::<Vec<u64>>()
        ),
        (24, 24, 24)
    );
    // niches:
    assert_eq!(size_of::<Option<Box<u8>>>(), 8);
    assert_eq!(size_of::<Option<&u8>>(), 8);
    assert_eq!(size_of::<Option<NonZeroU32>>(), 4);
    assert_eq!(size_of::<Option<bool>>(), 1);
    assert_eq!(size_of::<Option<Option<bool>>>(), 1);
    assert_eq!(size_of::<Option<char>>(), 4);
    assert_eq!(size_of::<Option<String>>(), 24);
    assert_eq!(
        size_of::<Option<u32>>(),
        8,
        "u32 has no niche: needs a tag + padding"
    );
    assert_eq!(size_of::<Option<u8>>(), 2);
    // enums:
    assert_eq!(size_of::<Three>(), 1);
    assert_eq!(size_of::<WithData>(), 8); // tag + u32 payload, aligned to 4
    assert_eq!(size_of::<Option<Three>>(), 1);
    // alignment:
    assert_eq!(
        (
            align_of::<u8>(),
            align_of::<u32>(),
            align_of::<u64>(),
            align_of::<&u8>()
        ),
        (1, 4, 8, 8)
    );
    assert_eq!(align_of::<[u8; 7]>(), 1);
    assert_eq!(size_of::<(u8, u32)>() % align_of::<(u8, u32)>(), 0);
    assert_eq!(size_of::<[u32; 5]>(), 20);
    assert_eq!(mem::size_of_val("héllo"), 6);
}

// ---------------------------------------------------------------------------
// Q5. layout and repr
// ---------------------------------------------------------------------------
/// ANSWER: The default `repr(Rust)` layout is UNSPECIFIED: the compiler may reorder fields to minimise padding (largest-first
/// is typical) and may change between versions, so never assume offsets or transmute structs. `repr(C)` fixes C layout (declaration
/// order, C padding rules): required for FFI and when you need defined offsets. `repr(transparent)` (one non-ZST field) guarantees
/// the same layout and ABI as that field (newtypes for FFI). `repr(packed)` removes padding (alignment 1) but makes references to
/// fields potentially misaligned UB (taking `&packed.field` is error E0793; copy the field out). `repr(u8)` etc. on an
/// enum sets the discriminant type (and size); `repr(align(N))` raises alignment (cache-line padding).
///
/// REALLY TESTING: padding awareness and when layout is guaranteed.
/// WRONG: "fields are stored in the order written" (only with repr(C)).
/// FOLLOW-UP: how to reduce a struct's size? Order fields by alignment (the compiler already does) or use smaller types.
struct RustLayout {
    a: u8,
    b: u32,
    c: u8,
}
#[repr(C)]
struct CLayout {
    a: u8,
    b: u32,
    c: u8,
}
#[repr(C, packed)]
struct Packed {
    a: u8,
    b: u32,
    c: u8,
}
#[repr(transparent)]
struct Meters(f64);
#[repr(u8)]
enum Color {
    Red = 1,
    Green = 2,
    Blue = 4,
}
#[repr(align(64))]
struct CacheLine(u8);
fn q5_layout_and_repr() {
    assert_eq!(
        size_of::<RustLayout>(),
        8,
        "reordered: b, a, c + 2 padding bytes"
    );
    assert_eq!(size_of::<CLayout>(), 12, "a(1)+pad(3)+b(4)+c(1)+pad(3)");
    assert_eq!(align_of::<CLayout>(), 4);
    assert_eq!(mem::offset_of!(CLayout, a), 0);
    assert_eq!(mem::offset_of!(CLayout, b), 4);
    assert_eq!(mem::offset_of!(CLayout, c), 8);
    assert_eq!(size_of::<Packed>(), 6);
    assert_eq!(align_of::<Packed>(), 1);
    let p = Packed {
        a: 1,
        b: 0xdead_beef,
        c: 3,
    };
    // let r = &p.b;                    // error[E0793]: reference to packed field is unaligned
    let copy = p.b; // copying the field out is fine
    assert_eq!((copy, p.a, p.c), (0xdead_beef, 1, 3));
    assert_eq!(size_of::<Meters>(), size_of::<f64>());
    assert_eq!(align_of::<Meters>(), align_of::<f64>());
    assert_eq!(size_of::<Color>(), 1);
    assert_eq!(
        (Color::Red as u8, Color::Green as u8, Color::Blue as u8),
        (1, 2, 4)
    );
    assert_eq!((size_of::<CacheLine>(), align_of::<CacheLine>()), (64, 64));
    let _ = (
        RustLayout { a: 1, b: 2, c: 3 }.a,
        CLayout { a: 0, b: 0, c: 0 }.c,
    );
}

fn main() {
    q1_five_superpowers();
    println!("Q1: ok");
    q2_soundness();
    println!("Q2: ok");
    q3_raw_pointers_maybeuninit();
    println!("Q3: ok");
    q4_sizes_and_niches();
    println!("Q4: ok");
    q5_layout_and_repr();
    println!("Q5: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_wrapper_checks_before_the_unchecked_read() {
        assert_eq!(get_pair(&[7, 8], 0), Some((7, 8)));
        assert_eq!(get_pair(&[7], 0), None);
        assert_eq!(get_pair(&[], 0), None);
    }

    #[test]
    fn buf_never_reads_an_uninitialised_slot() {
        let mut b = Buf::new(2);
        assert_eq!(b.get(0), None, "nothing pushed yet");
        assert_eq!(b.push(1), Ok(()));
        assert_eq!(b.push(2), Ok(()));
        assert_eq!(b.push(3), Err(3), "full: the value comes back");
        assert_eq!((b.get(1), b.get(2)), (Some(2), None));
    }

    #[test]
    fn repr_changes_size_and_alignment() {
        assert_eq!(
            size_of::<CLayout>(),
            12,
            "declared order: 1 + 3 padding + 4 + 1 + 3 padding"
        );
        assert_eq!(size_of::<Packed>(), 6);
        assert_eq!(size_of::<Meters>(), size_of::<f64>());
        assert_eq!(align_of::<CacheLine>(), 64);
        assert_eq!(size_of::<Option<&u8>>(), size_of::<&u8>(), "the null niche");
    }
}
