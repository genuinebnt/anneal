//! Choose a prefetch distance from the measured cost of an iteration, the rule used in ClickHouse's `PrefetchingHelper`
//! (read from its source, not run here): distance = `4 * assumed_miss_latency / ns_per_iteration`, clamped to 4..=32.
//! The idea: you want the prefetch to land about one memory latency before use, and the number of iterations that fit in one
//! latency is `latency / iteration_cost`. The factor of 4 is slack, because the real latency under load is higher than the
//! idle figure.

pub const ASSUMED_LATENCY_NS: f64 = 100.0;
/// Iterations timed before the distance is chosen, and the clamp on the distance, all as in ClickHouse.
pub const SAMPLE: usize = 100;
pub const MIN: usize = 4;
pub const MAX: usize = 32;

pub fn distance(ns_per_iteration: f64, min: usize, max: usize) -> usize {
    if ns_per_iteration <= 0.0 {
        return max;
    }
    ((4.0 * ASSUMED_LATENCY_NS / ns_per_iteration).ceil() as usize).clamp(min, max)
}
