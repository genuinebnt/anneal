/// The sum of `values[i] * weights[i]` for every index of `values`. Weights past the end of `values` are ignored.
/// Panics when `weights` is shorter than `values`.
#[allow(clippy::needless_range_loop)]
pub fn weighted_sum(values: &[u32], weights: &[u32]) -> u64 {
    let mut total = 0u64;
    for i in 0..values.len() {
        total += values[i] as u64 * weights[i] as u64;
    }
    total
}
