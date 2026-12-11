//! Filter kernels over an `i32` column. Each takes a predicate `col[i] < c` and returns the SELECTION VECTOR: the indexes of the
//! rows that pass, in order. The next operator then touches only those rows.
//!
//! Four implementations of the same function, from simple to fast:
//! * `branchy`: `if x < c { push }`. Fast when the branch is predictable (nearly all rows pass or nearly none), and slow near 50%
//!   because the CPU guesses wrong and pays about 15 cycles each time.
//! * `branchless`: always write the index, advance the output position by 0 or 1. The same work for every row, so its speed does not depend on selectivity.
//! * `avx2`: compare 8 rows at once, turn the 8 results into an 8-bit mask, look the mask up in a 256-entry table that says how to
//!   pack the passing lanes to the front, and store all 8 lanes (the extras are overwritten by the next store).
//! * `best`: runtime choice, AVX2 if the CPU has it.

/// For each 8-bit mask, the lane numbers of its set bits packed to the front (the rest are zero).
/// `LUT[0b0000_0101] = [0, 2, 0, 0, 0, 0, 0, 0]`: lanes 0 and 2 passed.
pub static LUT: [[u32; 8]; 256] = build_lut();

const fn build_lut() -> [[u32; 8]; 256] {
    let mut t = [[0u32; 8]; 256];
    let mut m = 0;
    while m < 256 {
        let mut k = 0;
        let mut lane = 0;
        while lane < 8 {
            if (m >> lane) & 1 == 1 {
                t[m][k] = lane as u32;
                k += 1;
            }
            lane += 1;
        }
        m += 1;
    }
    t
}

pub fn branchy(col: &[i32], c: i32, out: &mut Vec<u32>) {
    out.clear();
    for (i, x) in col.iter().enumerate() {
        if *x < c {
            out.push(i as u32);
        }
    }
}

pub fn branchless(col: &[i32], c: i32, out: &mut Vec<u32>) {
    out.clear();
    out.resize(col.len(), 0);
    let mut k = 0;
    for (i, x) in col.iter().enumerate() {
        out[k] = i as u32; // always written; `k` moves only if the row passed, so a failed write is overwritten next time
        k += (*x < c) as usize;
    }
    out.truncate(k);
}

pub fn avx2_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// The AVX2 kernel; falls back to `branchless` where AVX2 does not exist, so it is always safe to call.
pub fn avx2(col: &[i32], c: i32, out: &mut Vec<u32>) {
    #[cfg(target_arch = "x86_64")]
    if avx2_available() {
        // SAFETY: the CPU feature was just checked at run time.
        unsafe { avx2_impl(col, c, out) };
        return;
    }
    branchless(col, c, out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn avx2_impl(col: &[i32], c: i32, out: &mut Vec<u32>) {
    use std::arch::x86_64::*;
    out.clear();
    // Each store writes 8 lanes even if fewer pass, so leave 8 spare slots past the last real result.
    out.reserve(col.len() + 8);
    let base = out.as_mut_ptr();
    let mut n = 0usize;
    let cv = _mm256_set1_epi32(c);
    let mut idx = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
    let step = _mm256_set1_epi32(8);
    let chunks = col.chunks_exact(8);
    let rest = chunks.remainder();
    for ch in chunks {
        let v = unsafe { _mm256_loadu_si256(ch.as_ptr() as *const __m256i) };
        // c > v  is  v < c  (AVX2 has signed greater-than but no less-than)
        let lt = _mm256_cmpgt_epi32(cv, v);
        let mask = _mm256_movemask_ps(_mm256_castsi256_ps(lt)) as usize;
        let perm = unsafe { _mm256_loadu_si256(LUT[mask].as_ptr() as *const __m256i) };
        let packed = _mm256_permutevar8x32_epi32(idx, perm);
        unsafe { _mm256_storeu_si256(base.add(n) as *mut __m256i, packed) };
        n += mask.count_ones() as usize;
        idx = _mm256_add_epi32(idx, step);
    }
    let done = col.len() - rest.len();
    for (j, x) in rest.iter().enumerate() {
        unsafe { *base.add(n) = (done + j) as u32 };
        n += (*x < c) as usize;
    }
    // SAFETY: `n <= col.len()` slots were written, and capacity is at least col.len() + 8.
    unsafe { out.set_len(n) };
}

pub fn best(col: &[i32], c: i32, out: &mut Vec<u32>) {
    avx2(col, c, out)
}

// ---- bitmaps ---------------------------------------------------------------------------------------------------------

/// The predicate as a bitmap, one bit per row (bit i of word i/64). Cheap to AND two predicates together and to count.
pub fn bitmap_lt(col: &[i32], c: i32) -> Vec<u64> {
    let mut words = vec![0u64; col.len().div_ceil(64)];
    for (w, chunk) in words.iter_mut().zip(col.chunks(64)) {
        let mut bits = 0u64;
        for (j, x) in chunk.iter().enumerate() {
            bits |= ((*x < c) as u64) << j;
        }
        *w = bits;
    }
    words
}

pub fn bitmap_and(a: &[u64], b: &[u64]) -> Vec<u64> {
    a.iter().zip(b).map(|(x, y)| x & y).collect()
}

pub fn bitmap_count(b: &[u64]) -> usize {
    b.iter().map(|w| w.count_ones() as usize).sum()
}

/// Bitmap to selection vector: visit only the set bits, using `trailing_zeros` to jump to the next one.
pub fn bitmap_to_sel(b: &[u64]) -> Vec<u32> {
    let mut out = Vec::with_capacity(bitmap_count(b));
    for (wi, w) in b.iter().enumerate() {
        let mut w = *w;
        while w != 0 {
            out.push((wi * 64) as u32 + w.trailing_zeros());
            w &= w - 1; // clear the lowest set bit
        }
    }
    out
}

// ---- aggregates ------------------------------------------------------------------------------------------------------

pub fn sum_selected(col: &[i32], sel: &[u32]) -> i64 {
    sel.iter().map(|i| col[*i as usize] as i64).sum()
}

/// `sum(x) where x < c` without materialising a selection vector: mask the lanes that fail to zero and add.
pub fn sum_where_lt_scalar(col: &[i32], c: i32) -> i64 {
    col.iter().map(|x| if *x < c { *x as i64 } else { 0 }).sum()
}

pub fn sum_where_lt(col: &[i32], c: i32) -> i64 {
    #[cfg(target_arch = "x86_64")]
    if avx2_available() {
        // SAFETY: the CPU feature was just checked at run time.
        return unsafe { sum_where_lt_avx2(col, c) };
    }
    sum_where_lt_scalar(col, c)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn sum_where_lt_avx2(col: &[i32], c: i32) -> i64 {
    use std::arch::x86_64::*;
    let cv = _mm256_set1_epi32(c);
    let mut acc = _mm256_setzero_si256(); // four 64-bit partial sums
    let chunks = col.chunks_exact(8);
    let rest = chunks.remainder();
    for ch in chunks {
        let v = unsafe { _mm256_loadu_si256(ch.as_ptr() as *const __m256i) };
        let keep = _mm256_and_si256(v, _mm256_cmpgt_epi32(cv, v)); // lanes that failed become 0
        // Widen to 64 bits before adding, so 2^31-ish values cannot overflow a 32-bit lane.
        acc = _mm256_add_epi64(acc, _mm256_cvtepi32_epi64(_mm256_castsi256_si128(keep)));
        acc = _mm256_add_epi64(acc, _mm256_cvtepi32_epi64(_mm256_extracti128_si256(keep, 1)));
    }
    let mut lanes = [0i64; 4];
    unsafe { _mm256_storeu_si256(lanes.as_mut_ptr() as *mut __m256i, acc) };
    lanes.iter().sum::<i64>() + sum_where_lt_scalar(rest, c)
}
