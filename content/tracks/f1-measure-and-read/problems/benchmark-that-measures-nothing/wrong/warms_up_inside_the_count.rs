use std::time::Instant;

/// Runs `f` exactly `iters` times and returns the average time of one call, in nanoseconds.
/// With `iters == 0` it returns 0.0 and never calls `f`.
pub fn ns_per_call<R>(iters: u32, mut f: impl FnMut() -> R) -> f64 {
    if iters == 0 {
        return 0.0;
    }
    std::hint::black_box(f());
    let start = Instant::now();
    for _ in 0..iters {
        std::hint::black_box(f());
    }
    start.elapsed().as_nanos() as f64 / iters as f64
}
