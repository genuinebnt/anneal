//! What `&mut` lets the compiler assume.
//!
//! A `&mut T` is a promise that nothing else reads or writes that memory while the reference lives. Rust tells LLVM so, with the
//! `noalias` attribute on the parameter. LLVM can then keep a value in a register across a store, skip a reload, and vectorize a
//! loop without first checking that the arrays do not overlap. Raw pointers carry no such promise.
//!
//! `asm/noalias.rs` has four pairs of functions. The assembly is in the README table, and `tests/asm_noalias.rs` compiles the file and
//! checks it. This module has the same loops for timing, and the aliasing case itself, where two raw pointers name the same
//! memory and the safe signature would have refused to compile.

use crate::ns_per;
use std::hint::black_box;

pub fn axpy_ref(dst: &mut [f32], src: &[f32]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d += 2.0 * *s;
    }
}

/// # Safety
/// `dst` and `src` must be valid for `n` elements. They may overlap.
pub unsafe fn axpy_ptr(dst: *mut f32, src: *const f32, n: usize) {
    for i in 0..n {
        // SAFETY: the caller guarantees `n` valid elements behind each pointer.
        unsafe { *dst.add(i) += 2.0 * *src.add(i) };
    }
}

/// With raw pointers the same memory can be both arguments, and the result is defined: each element reads, then writes.
pub fn axpy_in_place_via_pointers(v: &mut [f32]) {
    let p = v.as_mut_ptr();
    // SAFETY: `p` is valid for `v.len()` elements and is both source and destination; element `i` is read before it is written
    // and no other element is touched, so the result is the same as `v[i] += 2.0 * v[i]`.
    unsafe { axpy_ptr(p, p, v.len()) };
}

/// Nanoseconds per element, both forms, on `n` elements.
pub fn time(n: usize) -> (f64, f64) {
    let mut dst = vec![1.0f32; n];
    let src = vec![0.5f32; n];
    let r = ns_per(n as f64, || axpy_ref(black_box(&mut dst), black_box(&src)));
    let p = ns_per(n as f64, || {
        // SAFETY: both buffers have `n` elements and do not overlap.
        unsafe { axpy_ptr(black_box(dst.as_mut_ptr()), black_box(src.as_ptr()), n) }
    });
    (r, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_forms_compute_the_same() {
        let src: Vec<f32> = (0..1000).map(|i| i as f32).collect();
        let mut a = vec![1.0f32; 1000];
        let mut b = a.clone();
        axpy_ref(&mut a, &src);
        // SAFETY: separate buffers of 1000.
        unsafe { axpy_ptr(b.as_mut_ptr(), src.as_ptr(), 1000) };
        assert_eq!(a, b);
    }

    #[test]
    fn raw_pointers_may_alias_and_the_result_is_defined() {
        let mut v: Vec<f32> = (0..64).map(|i| i as f32).collect();
        axpy_in_place_via_pointers(&mut v);
        assert!(v.iter().enumerate().all(|(i, &x)| x == i as f32 * 3.0));
    }

    #[test]
    fn overlapping_by_one_element_is_defined_for_pointers_and_gives_a_sequential_result() {
        // dst[i] += 2 * src[i] with src = dst + 1: element i reads element i+1 before it is rewritten, in order.
        let mut v: Vec<f32> = (0..9).map(|i| i as f32).collect();
        let p = v.as_mut_ptr();
        // SAFETY: both pointers are inside `v`; dst has 8 elements and src starts one later, still in bounds.
        unsafe { axpy_ptr(p, p.add(1), 8) };
        let want: Vec<f32> = (0..8).map(|i| i as f32 + 2.0 * (i + 1) as f32).collect();
        assert_eq!(&v[..8], &want[..]);
    }
}
