//! RECIPE 5852 (interview): Unsafe Rust and memory layout questions: stack vs heap, how `Vec` grows, UTF-8 strings, integer overflow, `as` casts, and what replaces `transmute`.
//! LEVEL: advanced
//! Use in: interview preparation, reasoning about allocation, overflow and `as` casts, reviewing code that reinterprets bytes.   Run: cargo run --release --example rust_unsafe_memory_layout_qa_heap_strings_numbers
//! COMMON USES: sizing buffers with `with_capacity`, byte vs char handling in text code, checked and wrapping arithmetic, `to_bits` and `from_le_bytes` instead of `transmute`.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233460429/rust-interview-questions/
//! Part 2 of 3 of the unsafe and memory layout questions. Before: rust_unsafe_memory_layout_qa.rs (Q1-Q5). Next: rust_unsafe_memory_layout_qa_pin_drop_ffi.rs (Q12-Q17).
//!
//! QUESTION BANK
//! Q6. Stack vs heap: where does each value live? [Easy] [asked: very common]
//! Q7. How does `Vec` grow, and why is `push` amortised O(1)? [Medium] [asked: very common]
//! Q8. Why is `String` UTF-8, and what are bytes vs chars vs graphemes? [Medium] [asked: very common]
//! Q9. What happens on integer overflow (debug vs release)? [Easy] [asked: very common]
//! Q10. What are the pitfalls of `as` casts? [Medium] [asked: common]
//! Q11. Why is `transmute` dangerous and what replaces it? [Hard] [asked: common]

use std::hint::black_box;
use std::mem::{self, align_of, size_of};
use std::panic;

fn quiet<R>(f: impl FnOnce() -> R) -> R {
    let old = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let r = f();
    panic::set_hook(old);
    r
}

// ---------------------------------------------------------------------------
// Q6. stack vs heap
// ---------------------------------------------------------------------------
/// ANSWER: Locals (and fixed-size values: ints, arrays, structs, the 24-byte `Vec`/`String` HEADERS) live in the stack frame, allocated
/// and freed by moving the stack pointer: very fast, size fixed at compile time, limited (typically 8 MiB main thread, 2 MiB spawned).
/// Heap memory comes from the allocator (`Box`, `Vec`/`String` buffers, `Rc`/`Arc` contents): dynamic size and lifetime, slower
/// (alloc/free, cache misses), freed by `Drop`. A `Vec<u8>` of one million bytes is a 24-byte header on the stack pointing to 1 MB on the
/// heap. `static`s and string literals live in the binary's data segment. Moving a Vec copies 24 bytes, not the elements.
///
/// REALLY TESTING: where memory comes from and why `Box::new([0; BIG])` can still overflow the stack (array built on the stack first).
/// WRONG: "everything in Rust is on the stack unless you use Box" (Vec/String/HashMap data is heap) or "Box is faster".
/// FOLLOW-UP: how to allocate a huge array directly on the heap? `vec![0; N].into_boxed_slice()`.
static GLOBAL: u64 = 42;
fn q6_stack_vs_heap() {
    let local = 1u64;
    let boxed = Box::new(2u64);
    let v = vec![0u8; 1_000_000];
    assert_eq!(
        size_of_val(&v),
        24,
        "stack header size is independent of len"
    );
    assert_eq!(
        v.len() * size_of::<u8>(),
        1_000_000,
        "the elements are on the heap"
    );
    let moved = v; // moves 24 bytes
    assert_eq!(moved.as_ptr() as usize % align_of::<u8>(), 0);
    let stack_addr = &local as *const u64 as usize;
    let heap_addr = &*boxed as *const u64 as usize;
    let static_addr = &GLOBAL as *const u64 as usize;
    assert_ne!(stack_addr, heap_addr);
    assert_ne!(heap_addr, static_addr);
    assert_ne!(stack_addr, static_addr);
    // The box pointer itself is a stack value; the heap address does not change when the Box is moved.
    let before = &*boxed as *const u64;
    let b2 = boxed;
    assert_eq!(before, &*b2 as *const u64);
    // Heap-direct big allocation:
    let big = vec![0u8; 64 * 1024 * 1024].into_boxed_slice();
    assert_eq!(big.len(), 64 * 1024 * 1024);
    // let overflow = [0u8; 64 * 1024 * 1024];   // would overflow an 8 MiB stack at runtime
}

// ---------------------------------------------------------------------------
// Q7. Vec growth
// ---------------------------------------------------------------------------
/// ANSWER: A `Vec` is (ptr, capacity, len). When `len == capacity` a push reallocates to a larger buffer, currently max(2 x capacity,
/// needed, small minimum), and moves the elements; the exact factor is an implementation detail, but geometric growth is the
/// reason `push` is amortised O(1): n pushes cost O(n) total since copy work forms a geometric series (n/2 + n/4 + ... < n), though
/// one individual push can be O(n). `Vec::with_capacity(n)` allocates once; `reserve` hints; `shrink_to_fit` releases slack
/// (best effort); `clear` keeps capacity. Reallocation invalidates pointers/references to elements (hence the borrow rule).
///
/// REALLY TESTING: amortised analysis and capacity vs length.
/// WRONG: "push is O(1) worst-case" or "capacity == length".
/// FOLLOW-UP: why `Vec::with_capacity` in hot loops? Avoids log n reallocations and copies.
#[allow(clippy::vec_init_then_push)] // one push on an empty `Vec<()>` is what the question measures
fn q7_vec_growth() {
    let mut v: Vec<u32> = Vec::new();
    assert_eq!(
        (v.len(), v.capacity()),
        (0, 0),
        "no allocation until first push"
    );
    let mut caps = vec![v.capacity()];
    for i in 0..1000 {
        v.push(i);
        if v.capacity() != *caps.last().unwrap() {
            caps.push(v.capacity());
        }
    }
    // every growth from a non-empty buffer at least doubles (current implementation: exactly doubles)
    for w in caps.windows(2).skip(1) {
        assert!(w[1] >= 2 * w[0], "geometric growth: {} -> {}", w[0], w[1]);
    }
    assert!(
        caps.len() <= 12,
        "1000 pushes needed only {} allocations",
        caps.len() - 1
    );
    assert!(v.capacity() >= 1000);

    let mut w: Vec<u32> = Vec::with_capacity(1000);
    let ptr = w.as_ptr();
    for i in 0..1000 {
        w.push(i);
    }
    assert_eq!(w.as_ptr(), ptr, "no reallocation: the buffer never moved");
    let before = v.capacity();
    v.truncate(10);
    assert_eq!(v.capacity(), before, "truncate keeps the capacity");
    v.shrink_to_fit();
    assert!(v.capacity() < before && v.capacity() >= 10);
    // Amortised cost: count element copies during growth for n pushes (copies ~ capacity at each reallocation).
    let n = 1 << 16;
    let mut copies = 0usize;
    let mut vv: Vec<u8> = Vec::new();
    for i in 0..n {
        let cap = vv.capacity();
        vv.push(i as u8);
        if vv.capacity() != cap {
            copies += vv.len() - 1; // elements moved to the new buffer
        }
    }
    assert!(
        copies < 2 * n,
        "total copies {copies} < 2n for n = {n}: amortised O(1) per push"
    );
    // Zero-sized elements never allocate:
    let mut z: Vec<()> = Vec::new();
    z.push(());
    assert_eq!(z.capacity(), usize::MAX);
}

// ---------------------------------------------------------------------------
// Q8. UTF-8
// ---------------------------------------------------------------------------
/// ANSWER: `String`/`str` are guaranteed valid UTF-8, a variable-width encoding (1-4 bytes per `char`, a Unicode scalar value).
/// `len()` is BYTES, `chars()` iterates scalar values (O(n)), and what users see as one character may be several
/// `char`s (a GRAPHEME CLUSTER: "e" + combining accent, emoji with modifiers; needs the `unicode-segmentation` crate). Because
/// of this there is no `s[i]` indexing (E0277: `String` cannot be indexed by integer) and byte-range slicing `&s[a..b]` PANICS if a
/// boundary is not on a char boundary (`is_char_boundary`). Benefits: ASCII-compatible, no endianness, self-synchronising, compact.
///
/// REALLY TESTING: bytes vs chars vs graphemes.
/// WRONG: "len() is the number of characters" / "chars are 1 byte".
/// FOLLOW-UP: how to get the nth char? `s.chars().nth(n)` (O(n)); `char_indices` for byte offsets.
fn q8_string_utf8() {
    let s = String::from("héllo");
    assert_eq!((s.len(), s.chars().count()), (6, 5));
    assert_eq!("é".len(), 2);
    assert_eq!("日".len(), 3);
    assert_eq!("🦀".len(), 4);
    assert_eq!('🦀'.len_utf8(), 4);
    assert_eq!("é".chars().next().unwrap() as u32, 0xE9);
    assert_eq!(&s[0..1], "h");
    assert_eq!(&s[1..3], "é");
    assert!(!s.is_char_boundary(2));
    let r = quiet(|| panic::catch_unwind(|| s[..black_box(2)].len()));
    assert!(r.is_err(), "slicing in the middle of `é` panics at runtime");
    assert!(
        s.get(0..2).is_none(),
        "`get` returns None instead of panicking"
    );
    assert_eq!(
        s.char_indices().map(|(i, _)| i).collect::<Vec<_>>(),
        [0, 1, 3, 4, 5]
    );
    // grapheme cluster: 1 visible character, 2 chars, 3 bytes
    let decomposed = "e\u{301}";
    assert_eq!((decomposed.chars().count(), decomposed.len()), (2, 3));
    assert_ne!(
        decomposed, "\u{e9}",
        "visually identical, different code points (needs normalisation)"
    );
    // from_utf8 validates; bytes are not text until validated
    assert!(String::from_utf8(vec![0xff, 0xfe]).is_err());
    assert_eq!(String::from_utf8_lossy(&[b'a', 0xff]), "a\u{fffd}");
    // FAILING (E0277): let c = s[0];   // `String` cannot be indexed by `{integer}`
    assert_eq!(s.chars().rev().collect::<String>(), "olléh");
}

// ---------------------------------------------------------------------------
// Q9. integer overflow
// ---------------------------------------------------------------------------
/// ANSWER: Arithmetic overflow is NOT undefined behaviour in Rust. In DEBUG builds (`overflow-checks` on) `+ - *` panic ("attempt
/// to add with overflow"); in RELEASE builds the default is two's-complement WRAPPING (configurable via
/// `[profile.release] overflow-checks = true`). Be explicit instead: `wrapping_*` (always wrap), `checked_*` (returns `Option`),
/// `saturating_*` (clamp to MIN/MAX), `overflowing_*` (value + overflow flag), `Wrapping<T>`. Division by zero and `i32::MIN / -1`
/// always panic. Constant expressions that overflow are a compile error (`deny(arithmetic_overflow)`). Array indexing is always bounds checked.
///
/// REALLY TESTING: knowing that behaviour differs by profile and which explicit methods to choose (hashing => wrapping, input => checked).
/// WRONG: "overflow is UB like in C" (signed overflow in C is UB; in Rust it is defined).
/// FOLLOW-UP: `usize` subtraction `a - b` with b > a: the classic underflow bug; use `checked_sub`/`abs_diff`.
fn q9_integer_overflow() {
    let max = black_box(255u8);
    assert_eq!(max.wrapping_add(1), 0);
    assert_eq!(max.checked_add(1), None);
    assert_eq!(max.saturating_add(1), 255);
    assert_eq!(max.overflowing_add(1), (0, true));
    assert_eq!(i32::MIN.wrapping_abs(), i32::MIN, "abs(MIN) overflows");
    assert_eq!(i32::MIN.checked_abs(), None);
    assert_eq!(5u32.checked_sub(6), None);
    assert_eq!(5u32.abs_diff(6), 1);
    assert_eq!(
        std::num::Wrapping(250u8) + std::num::Wrapping(10),
        std::num::Wrapping(4)
    );
    assert_eq!((-128i8).wrapping_neg(), -128);
    assert_eq!(200u8.saturating_mul(2), 255);
    assert_eq!(i64::MAX.wrapping_add(1), i64::MIN);

    // The plain operator: behaviour depends on the build profile.
    let r = quiet(|| panic::catch_unwind(|| black_box(255u8) + black_box(1u8)));
    if cfg!(debug_assertions) {
        assert!(r.is_err(), "debug: panics on overflow");
    } else {
        assert_eq!(r.unwrap(), 0, "release: wraps silently");
    }
    // Division by zero and MIN / -1 panic in every profile:
    assert!(quiet(|| panic::catch_unwind(|| black_box(1) / black_box(0))).is_err());
    assert!(quiet(|| panic::catch_unwind(|| black_box(i32::MIN) / black_box(-1))).is_err());
    // let x: u8 = 255 + 1;   // error: this arithmetic operation will overflow (deny-by-default lint)
}

// ---------------------------------------------------------------------------
// Q10. `as` casts
// ---------------------------------------------------------------------------
/// ANSWER: `as` is a primitive conversion that never fails and often loses information: integer narrowing TRUNCATES to the low bits;
/// signed<->unsigned reinterprets bits (`-1i32 as u32 == u32::MAX`); widening sign-extends signed and zero-extends unsigned; float -> int SATURATES
/// and maps NaN to 0 (defined since 1.45; earlier UB); int -> float rounds; `u8 as char` is allowed but `u32 as char` is not (use
/// `char::from_u32`). Prefer `From`/`Into` for lossless, `TryFrom` for checked, and `as` only when truncation/reinterpretation is the
/// intent. Casting pointers to integers and back loses provenance.
///
/// REALLY TESTING: silent data loss awareness.
/// WRONG: "`as` panics on overflow" or "`as` is the same as `into`".
/// FOLLOW-UP: clippy lints `cast_possible_truncation`, `cast_sign_loss`, `cast_possible_wrap`.
#[allow(clippy::cast_nan_to_int, clippy::char_lit_as_u8)] // these casts are the pitfalls the question shows
fn q10_as_casts() {
    assert_eq!(300i32 as u8, 44);
    assert_eq!(-1i32 as u32, 4_294_967_295);
    assert_eq!(-1i8 as u8, 255);
    assert_eq!(255u8 as i8, -1);
    assert_eq!(-1i8 as i32, -1, "sign extension");
    assert_eq!(255u8 as i32, 255, "zero extension");
    assert_eq!(-1i64 as usize, usize::MAX);
    assert_eq!(3.99f64 as i32, 3, "truncates toward zero");
    assert_eq!(-3.99f64 as i32, -3);
    assert_eq!(f64::NAN as i32, 0);
    assert_eq!(1e20f64 as i32, i32::MAX, "saturates");
    assert_eq!(-1e20f64 as i32, i32::MIN);
    assert_eq!(-5.0f64 as u8, 0);
    assert_eq!(
        16_777_217i32 as f32, 16_777_216.0,
        "f32 cannot represent 2^24 + 1"
    );
    assert_eq!(true as i32 + false as i32, 1);
    assert_eq!(97u8 as char, 'a');
    assert_eq!('€' as u32, 0x20AC);
    assert_eq!('€' as u8, 0xAC, "char -> u8 truncates");
    assert_eq!(char::from_u32(0xD800), None, "surrogates are not chars");
    // Checked alternatives:
    assert!(u8::try_from(300i32).is_err());
    assert_eq!(u8::try_from(200i32), Ok(200));
    assert_eq!(i64::from(7u32), 7);
    // let c = 65u32 as char;   // error[E0604]: only `u8` can be cast as `char`, not `u32`
}

// ---------------------------------------------------------------------------
// Q11. transmute
// ---------------------------------------------------------------------------
/// ANSWER: `mem::transmute::<A, B>(a)` reinterprets the BITS of `a` as `B` (sizes must match at compile time: E0512 otherwise). It is
/// the most dangerous unsafe function: it ignores validity invariants (`transmute::<u8, bool>(2)` is UB, as is making a
/// reference with a longer lifetime or transmuting `Vec<T>` to `Vec<U>` whose layout is unspecified), alignment of references, and
/// `repr(Rust)` struct layout. Use safe tools: `to_bits/from_bits`, `to_ne_bytes/from_ne_bytes`, `as` casts, `bytemuck`/`zerocopy` for
/// plain-old-data, `char::from_u32`, `slice::align_to`, `ptr::cast`. Legitimate uses: function pointers, `MaybeUninit` arrays,
/// FFI with repr(C)/repr(transparent) types.
///
/// REALLY TESTING: whether you reach for transmute first (bad) or last (good).
/// WRONG: "transmute is a faster cast".
/// FOLLOW-UP: `transmute_copy`, why `ptr::read_unaligned`?
#[allow(clippy::bool_assert_comparison, clippy::eq_op)] // the validated bool check is spelled out on purpose
fn q11_transmute() {
    // SAFETY: [u8; 4] and u32 have identical size and every bit pattern is a valid u32.
    #[allow(unnecessary_transmutes)] // the lint is the point: a safe alternative exists
    let via_transmute: u32 = unsafe { mem::transmute::<[u8; 4], u32>([1, 2, 3, 4]) };
    let via_safe = u32::from_ne_bytes([1, 2, 3, 4]);
    assert_eq!(via_transmute, via_safe);
    assert_eq!(1.0f32.to_bits(), 0x3f80_0000);
    assert_eq!(f32::from_bits(0x4000_0000), 2.0);
    // FAILING (E0512): transmute::<u32, u64>(1)   // cannot transmute between types of different sizes
    // UB (do not run): let b: bool = unsafe { mem::transmute::<u8, bool>(2) };   // invalid value for bool
    // UB: transmute::<&'a T, &'static T>(r)   // fabricates a lifetime; use Box::leak or restructure
    // Safe validated alternative for the bool case:
    assert_eq!(2u8 != 0, true);
    // fn pointers are a valid use: SAFETY: same ABI and size.
    fn double(x: i32) -> i32 {
        x * 2
    }
    let addr = double as fn(i32) -> i32 as usize;
    // SAFETY: `addr` is the address of a function with exactly this signature obtained just above.
    let f: fn(i32) -> i32 = unsafe { mem::transmute::<usize, fn(i32) -> i32>(addr) };
    assert_eq!(f(4), 8);
}

fn main() {
    q6_stack_vs_heap();
    println!("Q6: ok");
    q7_vec_growth();
    println!("Q7: ok");
    q8_string_utf8();
    println!("Q8: ok");
    q9_integer_overflow();
    println!("Q9: ok");
    q10_as_casts();
    println!("Q10: ok");
    q11_transmute();
    println!("Q11: ok");
}

#[cfg(test)]
mod tests {
    #[test]
    fn checked_wrapping_and_saturating_say_what_overflow_does() {
        assert_eq!(250u8.checked_add(10), None);
        assert_eq!(250u8.wrapping_add(10), 4);
        assert_eq!(250u8.saturating_add(10), 255);
        assert_eq!(250u8.overflowing_add(10), (4, true));
    }

    #[test]
    fn bytes_and_chars_count_differently() {
        let s = "héllo";
        assert_eq!(s.len(), 6, "é is two bytes in UTF-8");
        assert_eq!(s.chars().count(), 5);
        assert!(!s.is_char_boundary(2), "byte 2 is inside é");
    }

    #[test]
    fn with_capacity_avoids_regrowth() {
        let mut v: Vec<u32> = Vec::with_capacity(100);
        let p = v.as_ptr();
        v.extend(0..100);
        assert_eq!(
            v.as_ptr(),
            p,
            "no reallocation within the reserved capacity"
        );
    }

    #[test]
    fn safe_replacements_for_transmute_round_trip() {
        assert_eq!(f32::from_bits(1.5f32.to_bits()), 1.5);
        assert_eq!(
            u32::from_le_bytes(0x0102_0304u32.to_le_bytes()),
            0x0102_0304
        );
    }
}
