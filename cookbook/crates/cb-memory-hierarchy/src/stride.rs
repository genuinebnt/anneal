//! Stride: the cost of touching memory the cache cannot reuse.
//!
//! Every access reads one `u32` from a 256 MiB array, at index `i * stride` wrapped to the array. The number of accesses
//! is the same for every stride, so the table shows only what the stride changes. A stride of 1 reads each 64-byte line 16
//! times in a row. A stride of 16 elements (64 bytes) reads each line once, so every access needs a new line.
//!
//! Keep the stride at 64 elements or less. The index wraps, so a larger stride touches only `ELEMS / stride` lines, the
//! footprint shrinks below the cache, and the time per read falls again for a reason that has nothing to do with the stride.
//! An earlier version of the table went to 4,096 elements and showed that fall as a speed-up.

pub const ELEMS: usize = 1 << 26; // 256 MiB of u32

pub fn array() -> Vec<u32> {
    (0..ELEMS as u32).collect()
}

/// Reads `accesses` elements at `i * stride` (wrapped) and returns their wrapping sum.
#[inline(never)]
pub fn sum_stride(v: &[u32], stride: usize, accesses: usize) -> u64 {
    assert!(v.len().is_power_of_two());
    let mask = v.len() - 1;
    let mut s = 0u64;
    let mut idx = 0usize;
    for _ in 0..accesses {
        s = s.wrapping_add(v[idx & mask] as u64);
        idx = idx.wrapping_add(stride);
    }
    s
}

/// The closed form of `sum_stride` for an array holding `0..len`: element `k` holds `k`.
pub fn expected(len: usize, stride: usize, accesses: usize) -> u64 {
    let mut s = 0u64;
    let mut idx = 0usize;
    for _ in 0..accesses {
        s = s.wrapping_add((idx & (len - 1)) as u64);
        idx = idx.wrapping_add(stride);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_matches_the_closed_form() {
        let v: Vec<u32> = (0..1024).collect();
        for stride in [1, 2, 3, 16, 17, 64, 1023, 1024, 5000] {
            assert_eq!(sum_stride(&v, stride, 5000), expected(1024, stride, 5000), "stride {stride}");
        }
    }

    #[test]
    fn stride_one_over_the_whole_array_is_the_arithmetic_series() {
        let v: Vec<u32> = (0..256).collect();
        assert_eq!(sum_stride(&v, 1, 256), 255 * 256 / 2);
    }
}
