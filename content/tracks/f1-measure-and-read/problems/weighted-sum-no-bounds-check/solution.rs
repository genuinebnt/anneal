/// The sum of `values[i] * weights[i]` for every index of `values`. Weights past the end of `values` are ignored.
/// Panics when `weights` is shorter than `values`.
pub fn weighted_sum(values: &[u32], weights: &[u32]) -> u64 {
    // One check here, before the loop: it panics when `weights` is too short and leaves a slice of exactly the length of
    // `values`, so the loop below has nothing left to check.
    let weights = &weights[..values.len()];
    let mut total = 0u64;
    for (&v, &w) in values.iter().zip(weights) {
        total += v as u64 * w as u64;
    }
    total
}
