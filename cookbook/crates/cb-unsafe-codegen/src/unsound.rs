//! Examples of undefined behaviour, for running under Miri. **Never run these in a normal build.**
//!
//! The `unsound` feature is off by default. Under Miri, `cargo +nightly miri test --features unsound -- --ignored` should report
//! an error for each. The environment that wrote this crate had no Miri (it needs a nightly toolchain), so none of these has been
//! run under it: what each *should* report is stated from the documentation of Stacked Borrows and Tree Borrows, not observed.
//! Run them on a machine that has Miri, and write down what it prints.

/// Two `&mut` to the same value, made through a raw pointer. Miri should report that using the first reference after the second
/// was created is not allowed by the aliasing model.
#[test]
#[ignore = "undefined behaviour; run under Miri only"]
pub fn two_mut_references_to_one_value() {
    let mut x = 5i32;
    let p = &mut x as *mut i32;
    // SAFETY: NOT SOUND. This is the example.
    let (a, b) = unsafe { (&mut *p, &mut *p) };
    *a += 1;
    *b += 1;
    assert_eq!(x, 7);
}

/// A reference that outlives the allocation it points into, after a `Vec` reallocates. Miri should report a use of freed memory.
#[test]
#[ignore = "undefined behaviour; run under Miri only"]
pub fn reference_into_a_vec_that_grew() {
    let mut v = vec![1u32, 2, 3];
    let first = &v[0] as *const u32;
    v.extend(0..1000);
    // SAFETY: NOT SOUND. `first` points into the old buffer.
    let x = unsafe { *first };
    assert_eq!(x, 1);
}

/// A read of memory that was never written. Miri should report reading uninitialized memory.
#[test]
#[ignore = "undefined behaviour; run under Miri only"]
pub fn read_of_uninitialized_memory() {
    let mut v: Vec<u32> = Vec::with_capacity(4);
    // SAFETY: NOT SOUND. The elements were never written.
    unsafe { v.set_len(4) };
    assert_eq!(v[0], 0);
}

/// A misaligned reference. Miri should report that the pointer is not aligned for `u32`.
#[test]
#[ignore = "undefined behaviour; run under Miri only"]
pub fn misaligned_reference() {
    let bytes = [0u8; 8];
    // SAFETY: NOT SOUND. `bytes` has alignment 1, so an offset of 1 is not 4-aligned.
    let r = unsafe { &*(bytes.as_ptr().add(1) as *const u32) };
    assert_eq!(*r, 0);
}
