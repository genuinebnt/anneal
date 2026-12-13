//! The safe, portable kernels. Each is written three ways, from slowest to fastest: one accumulator (`scalar`), four
//! accumulators by hand (`unroll4`), and `chunks_exact` with an array of lanes that LLVM keeps in one SIMD register
//! (`chunked`). Hamming distance over bit codes comes in two portable forms too: per byte and per 64-bit word.

pub(crate) fn dot_scalar(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = 0.0f32;
    for i in 0..a.len() {
        acc += a[i] * b[i];
    }
    acc
}
pub(crate) fn l2_scalar(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = 0.0f32;
    for i in 0..a.len() {
        let d = a[i] - b[i];
        acc += d * d;
    }
    acc
}

// ---------- 4 independent accumulators ----------
pub(crate) fn dot_unroll4(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (mut s0, mut s1, mut s2, mut s3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut i = 0;
    while i + 4 <= n {
        s0 += a[i] * b[i];
        s1 += a[i + 1] * b[i + 1];
        s2 += a[i + 2] * b[i + 2];
        s3 += a[i + 3] * b[i + 3];
        i += 4;
    }
    while i < n {
        s0 += a[i] * b[i];
        i += 1;
    }
    (s0 + s1) + (s2 + s3)
}
pub(crate) fn l2_unroll4(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len();
    let (mut s0, mut s1, mut s2, mut s3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut i = 0;
    while i + 4 <= n {
        let (d0, d1, d2, d3) = (
            a[i] - b[i],
            a[i + 1] - b[i + 1],
            a[i + 2] - b[i + 2],
            a[i + 3] - b[i + 3],
        );
        s0 += d0 * d0;
        s1 += d1 * d1;
        s2 += d2 * d2;
        s3 += d3 * d3;
        i += 4;
    }
    while i < n {
        let d = a[i] - b[i];
        s0 += d * d;
        i += 1;
    }
    (s0 + s1) + (s2 + s3)
}

// ---------- chunks_exact + array lanes: autovectorisation-friendly, safe ----------
pub(crate) const LANES: usize = 8;
pub(crate) fn dot_chunked(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; LANES];
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..LANES {
            lanes[l] += x[l] * y[l];
        }
    }
    let mut tail = 0.0f32;
    for (x, y) in ra.iter().zip(rb) {
        tail += x * y;
    }
    lanes.iter().sum::<f32>() + tail
}
pub(crate) fn l2_chunked(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; LANES];
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for l in 0..LANES {
            let d = x[l] - y[l];
            lanes[l] += d * d;
        }
    }
    let mut tail = 0.0f32;
    for (x, y) in ra.iter().zip(rb) {
        let d = x - y;
        tail += d * d;
    }
    lanes.iter().sum::<f32>() + tail
}

pub(crate) fn hamming_scalar(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}
pub(crate) fn hamming_u64(a: &[u8], b: &[u8]) -> u32 {
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    let mut t = 0u32;
    for (x, y) in ca.zip(cb) {
        t += (u64::from_le_bytes(x.try_into().unwrap())
            ^ u64::from_le_bytes(y.try_into().unwrap()))
        .count_ones();
    }
    t + hamming_scalar(ra, rb)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Small integers are exact in f32, so every summation order gives the same answer.
    fn ints(n: usize, off: f32) -> Vec<f32> {
        (0..n).map(|i| (i % 7) as f32 - 3.0 + off).collect()
    }

    #[test]
    fn every_portable_variant_agrees_exactly_on_integer_data_for_every_tail_length() {
        for n in 0..40 {
            let (a, b) = (ints(n, 0.0), ints(n, 1.0));
            let dot = dot_scalar(&a, &b);
            assert_eq!(dot_unroll4(&a, &b), dot, "unroll4 dot, n = {n}");
            assert_eq!(dot_chunked(&a, &b), dot, "chunked dot, n = {n}");
            let l2 = l2_scalar(&a, &b);
            assert_eq!(l2, n as f32, "every coordinate differs by exactly 1");
            assert_eq!(l2_unroll4(&a, &b), l2);
            assert_eq!(l2_chunked(&a, &b), l2);
        }
    }

    #[test]
    fn hamming_per_word_handles_the_bytes_after_the_last_full_word() {
        for len in 0..20 {
            let a: Vec<u8> = (0..len).map(|i| i as u8 * 37).collect();
            let b: Vec<u8> = (0..len).map(|i| !(i as u8)).collect();
            assert_eq!(hamming_u64(&a, &b), hamming_scalar(&a, &b), "len {len}");
        }
        assert_eq!(hamming_u64(&[0xff; 9], &[0; 9]), 72);
    }
}
