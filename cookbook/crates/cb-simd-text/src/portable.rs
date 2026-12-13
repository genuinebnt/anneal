//! Plain loops written so the compiler can vectorise them. Nothing here names an instruction set: what the compiler emits
//! depends on the `-C target-cpu` it is given, and that is the point of the table in the lesson.

/// Sum of bytes.
pub fn sum_u8(a: &[u8]) -> u64 {
    a.iter().map(|&x| x as u64).sum()
}

/// How many bytes equal `b`.
pub fn count_byte(a: &[u8], b: u8) -> usize {
    a.iter().filter(|&&x| x == b).count()
}

/// Saturating add of two byte slices into `out`.
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    for ((o, &x), &y) in out.iter_mut().zip(a).zip(b) {
        *o = x.saturating_add(y);
    }
}

/// Total number of set bits. Without the `popcnt` instruction (the x86-64 baseline has none) each word costs a bit-twiddling
/// sequence; with it, one instruction.
pub fn popcount(a: &[u64]) -> u64 {
    a.iter().map(|x| x.count_ones() as u64).sum()
}

/// `y += alpha * x` with a fused multiply-add. Without the FMA feature (the x86-64 baseline has none) `mul_add` is a call into
/// the C library per element, because a fused result cannot be built from a multiply and an add.
pub fn axpy_fma(alpha: f32, x: &[f32], y: &mut [f32]) {
    for (yi, &xi) in y.iter_mut().zip(x) {
        *yi = xi.mul_add(alpha, *yi);
    }
}

/// The same with a separate multiply and add, which the compiler may vectorise on any x86-64 CPU.
pub fn axpy_plain(alpha: f32, x: &[f32], y: &mut [f32]) {
    for (yi, &xi) in y.iter_mut().zip(x) {
        *yi += alpha * xi;
    }
}

/// The compile-time features this build was given, as `name=true/false`.
pub fn build_features() -> Vec<(&'static str, bool)> {
    #[cfg(target_arch = "x86_64")]
    {
        vec![
            ("sse4.2", cfg!(target_feature = "sse4.2")),
            ("popcnt", cfg!(target_feature = "popcnt")),
            ("avx", cfg!(target_feature = "avx")),
            ("avx2", cfg!(target_feature = "avx2")),
            ("fma", cfg!(target_feature = "fma")),
            ("bmi2", cfg!(target_feature = "bmi2")),
            ("avx512f", cfg!(target_feature = "avx512f")),
        ]
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        vec![("neon", cfg!(target_feature = "neon")), ("dotprod", cfg!(target_feature = "dotprod")), ("aes", cfg!(target_feature = "aes"))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_compute_what_they_say() {
        let a: Vec<u8> = (0..=255).collect();
        assert_eq!(sum_u8(&a), 255 * 256 / 2);
        assert_eq!(count_byte(&a, 7), 1);
        assert_eq!(count_byte(&[3, 3, 4, 3], 3), 3);
        let mut out = [0u8; 3];
        sat_add(&[200, 10, 255], &[100, 20, 1], &mut out);
        assert_eq!(out, [255, 30, 255]);
        assert_eq!(popcount(&[0, 1, u64::MAX, 0b1011]), 1 + 64 + 3);
        let (x, mut y) = ([1.0f32, 2.0, 3.0], [10.0f32, 10.0, 10.0]);
        axpy_fma(2.0, &x, &mut y);
        assert_eq!(y, [12.0, 14.0, 16.0]);
        axpy_plain(2.0, &x, &mut y);
        assert_eq!(y, [14.0, 18.0, 22.0]);
    }
}
