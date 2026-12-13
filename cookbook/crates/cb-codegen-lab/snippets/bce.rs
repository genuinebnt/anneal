// Seven ways to read a slice, as plain functions. The same text is compiled into the crate (for timing and the oracle
// tests) and handed to rustc on its own (for assembly facts), so the assembly described is the code that runs.

#[no_mangle]
pub fn bce_indexed(v: &[u32], n: usize) -> u32 {
    let mut s = 0u32;
    for i in 0..n {
        s = s.wrapping_add(v[i]); // `n` has no connection to `v.len()`
    }
    s
}

#[no_mangle]
pub fn bce_prefix(v: &[u32], n: usize) -> u32 {
    let v = &v[..n]; // one check here...
    let mut s = 0u32;
    for i in 0..v.len() {
        s = s.wrapping_add(v[i]); // ...so the loop bound is `v.len()` and no check is left inside
    }
    s
}

#[no_mangle]
pub fn bce_iter(v: &[u32], n: usize) -> u32 {
    v[..n].iter().fold(0u32, |a, &b| a.wrapping_add(b))
}

#[no_mangle]
pub fn bce_chunks(v: &[u32], n: usize) -> u32 {
    let v = &v[..n];
    let mut acc = [0u32; 4];
    let mut chunks = v.chunks_exact(4);
    for c in &mut chunks {
        for k in 0..4 {
            acc[k] = acc[k].wrapping_add(c[k]); // `c` has exactly 4 elements, so `k < 4` is known
        }
    }
    let tail = chunks.remainder().iter().fold(0u32, |a, &b| a.wrapping_add(b));
    acc.iter().fold(tail, |a, &b| a.wrapping_add(b))
}

#[no_mangle]
pub fn bce_gather_checked(v: &[u32], idx: &[u32]) -> u32 {
    let mut s = 0u32;
    for &i in idx {
        s = s.wrapping_add(v[i as usize]); // the index is data: each one is checked
    }
    s
}

/// # Safety
/// Every element of `idx` must be less than `v.len()`.
#[no_mangle]
pub unsafe fn bce_gather_unchecked(v: &[u32], idx: &[u32]) -> u32 {
    let mut s = 0u32;
    for &i in idx {
        s = s.wrapping_add(unsafe { *v.get_unchecked(i as usize) });
    }
    s
}

#[no_mangle]
pub fn bce_gather_clamped(v: &[u32], idx: &[u32]) -> u32 {
    // Not the same function: out-of-range indexes read the last element instead of panicking. It shows the price of
    // moving the check from a branch to arithmetic (`min`), and that no check is free.
    let last = v.len() - 1;
    let mut s = 0u32;
    for &i in idx {
        s = s.wrapping_add(v[(i as usize).min(last)]);
    }
    s
}
