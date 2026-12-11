//! Functions that differ only in whether the compiler may assume the pointers do not overlap.
//! `rustc --crate-type=lib -O --emit asm --target <triple> -o out.s noalias.rs`

#[no_mangle]
pub fn add_twice_ref(a: &mut i32, b: &i32) {
    *a += *b;
    *a += *b;
}

/// # Safety
/// `a` and `b` must be valid, and may be equal.
#[no_mangle]
pub unsafe fn add_twice_ptr(a: *mut i32, b: *const i32) {
    unsafe {
        *a += *b;
        *a += *b;
    }
}

#[no_mangle]
pub fn axpy_ref(dst: &mut [f32], src: &[f32]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d += 2.0 * *s;
    }
}

/// # Safety
/// `dst` and `src` must be valid for `n` elements; they may overlap.
#[no_mangle]
pub unsafe fn axpy_ptr(dst: *mut f32, src: *const f32, n: usize) {
    for i in 0..n {
        unsafe { *dst.add(i) += 2.0 * *src.add(i) };
    }
}

/// Returns the sum of `*b` read twice with a store to `a` between the reads.
#[no_mangle]
pub fn read_store_read_ref(a: &mut i32, b: &i32) -> i32 {
    let x = *b;
    *a = 7;
    x + *b
}

/// # Safety
/// Both pointers must be valid; they may be equal.
#[no_mangle]
pub unsafe fn read_store_read_ptr(a: *mut i32, b: *const i32) -> i32 {
    unsafe {
        let x = *b;
        *a = 7;
        x + *b
    }
}
