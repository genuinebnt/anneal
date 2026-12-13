//! Latency against throughput: the same sum with one, two, four, eight and sixteen accumulators.
//!
//! Floating-point addition is not associative, so the compiler may not reorder `((a+b)+c)+d`. A plain loop is therefore
//! one chain: each add waits for the one before. An add has a latency of about four cycles and the core can start two per
//! cycle, so one chain uses an eighth of what the core offers. Splitting the sum into `N` independent partial sums fills
//! the gap, until `N` reaches latency times throughput.

/// Sum with `N` independent accumulators. The tail is added to the first.
pub fn sum_f64<const N: usize>(v: &[f64]) -> f64 {
    let mut acc = [0.0f64; N];
    let mut chunks = v.chunks_exact(N);
    for c in &mut chunks {
        for k in 0..N {
            acc[k] += c[k];
        }
    }
    let mut total = 0.0;
    for a in acc {
        total += a;
    }
    for x in chunks.remainder() {
        total += x;
    }
    total
}

/// The same with integers, where reordering is allowed, so the compiler is free to do this itself. Kept as the control:
/// if it is as fast with one accumulator as with eight, the compiler already did the split.
pub fn sum_u64<const N: usize>(v: &[u64]) -> u64 {
    let mut acc = [0u64; N];
    let mut chunks = v.chunks_exact(N);
    for c in &mut chunks {
        for k in 0..N {
            acc[k] = acc[k].wrapping_add(c[k]);
        }
    }
    let mut total = 0u64;
    for a in acc {
        total = total.wrapping_add(a);
    }
    for x in chunks.remainder() {
        total = total.wrapping_add(*x);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use perf_measure::rng::Rng;

    #[test]
    fn every_split_gives_the_same_integer_sum() {
        let mut r = Rng(5);
        let v: Vec<u64> = (0..1003).map(|_| r.next_u64()).collect();
        let want = v.iter().fold(0u64, |a, &b| a.wrapping_add(b));
        assert_eq!(sum_u64::<1>(&v), want);
        assert_eq!(sum_u64::<2>(&v), want);
        assert_eq!(sum_u64::<4>(&v), want);
        assert_eq!(sum_u64::<8>(&v), want);
        assert_eq!(sum_u64::<16>(&v), want);
    }

    #[test]
    fn float_splits_agree_to_rounding() {
        let v: Vec<f64> = (0..1001).map(|i| 1.0 / (1.0 + i as f64)).collect();
        let want: f64 = v.iter().sum();
        for got in [sum_f64::<1>(&v), sum_f64::<2>(&v), sum_f64::<4>(&v), sum_f64::<8>(&v), sum_f64::<16>(&v)] {
            assert!((got - want).abs() < 1e-9, "{got} vs {want}");
        }
    }

    #[test]
    fn splits_handle_short_and_empty_input() {
        assert_eq!(sum_f64::<8>(&[]), 0.0);
        assert_eq!(sum_f64::<8>(&[1.0, 2.0, 3.0]), 6.0);
        assert_eq!(sum_u64::<16>(&[7]), 7);
    }
}
