//! The quantile checks: the sketch's error bound and the histogram's right-bucket promise on 60 datasets, and the
//! inputs at the edges that each failed before its fix.

use crate::Rng;
use crate::exposition::Registry;
use crate::instruments::{Histogram, Sketch, exact_quantile};

pub fn quantile_bounds_test() {
    let mut r = Rng(1);
    let mut worst_sketch: f64 = 0.0;
    let mut worst_fixed: f64 = 0.0;
    for trial in 0..60 {
        let mut values: Vec<f64> = (0..20_000)
            .map(|_| match trial % 3 {
                0 => r.exponential(20.0) + 0.001,
                1 => (r.unit() * 12.0).exp(), // log-uniform over five orders of magnitude
                _ => {
                    if r.unit() < 0.98 {
                        1.0 + r.unit()
                    } else {
                        500.0 + r.unit() * 100.0
                    }
                } // bimodal tail
            })
            .collect();
        let hist = Histogram::exponential(0.5, 2.0, 20);
        // two halves recorded separately, then merged
        let (mut a, mut b) = (Sketch::new(0.01), Sketch::new(0.01));
        for (i, &v) in values.iter().enumerate() {
            hist.observe(v);
            if i % 2 == 0 { a.record(v) } else { b.record(v) }
        }
        a.merge(&b);
        values.sort_by(f64::total_cmp);
        for q in [0.01, 0.5, 0.9, 0.99, 0.999, 1.0] {
            let truth = exact_quantile(&values, q);
            let error = (a.quantile(q).unwrap() - truth).abs() / truth;
            assert!(
                error <= 0.01 + 1e-9,
                "sketch bound violated: q={q} error={error}"
            );
            worst_sketch = worst_sketch.max(error);
            // fixed buckets: the estimate lies in the SAME bucket as the truth, and that is all
            let bucket = |x: f64| hist.bounds.partition_point(|&bound| bound < x);
            let estimate = hist.quantile(q).unwrap();
            assert_eq!(
                bucket(estimate),
                bucket(truth),
                "q={q}: {estimate} vs {truth}"
            );
            worst_fixed = worst_fixed.max((estimate - truth).abs() / truth);
        }
    }
    assert!(worst_fixed > 0.2);
    println!(
        "  60 datasets: sketch worst relative error {:.3}% (bound 1%); doubling buckets: right bucket always, worst error {:.0}%",
        worst_sketch * 100.0,
        worst_fixed * 100.0
    );
}

/// Inputs at the edges. Each block failed before the matching fix.
pub fn edge_case_test() {
    // 1. a q above 1 means "the largest"; it must not index past the buckets
    let h = Histogram::linear(10.0, 10.0, 3);
    h.observe(5.0);
    assert_eq!(h.quantile(1.5), h.quantile(1.0));
    // 2. no expected interval means no back-filling (a zero or negative one must not loop for ever)
    for interval in [0.0, -1.0] {
        let mut s = Sketch::new(0.01);
        s.record_corrected(5.0, interval);
        assert_eq!(s.count, 1);
    }
    // 3. NaN is not a measurement: it would sit in the lowest bucket and turn the sum into NaN for good
    let h = Histogram::linear(10.0, 10.0, 3);
    h.observe(f64::NAN);
    h.observe(5.0);
    assert_eq!((h.cumulative(), h.sum.get()), (vec![1, 1, 1, 1], 5.0));
    // 4. a repeated label name would make a line that a Prometheus server rejects
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // this panic is expected: keep it out of the output
    let repeated = std::panic::catch_unwind(|| {
        Registry::new(10).counter("x_total", "x", &[("a", "1"), ("a", "2")]);
    });
    std::panic::set_hook(hook);
    assert!(repeated.is_err(), "a repeated label name was accepted");
    // 5. when the first bound is not positive, 0 is not the bottom of the first bucket
    let h = Histogram::new(vec![-10.0, 10.0]);
    h.observe(-20.0);
    h.observe(-20.0);
    assert_eq!(h.quantile(0.5), Some(-10.0));
    // 6. rank is q * count, as in Prometheus: the median of 5 values has rank 2.5, halfway through the second bucket
    let h = Histogram::linear(10.0, 10.0, 3);
    [5.0, 10.0, 10.5, 29.0, 1000.0]
        .into_iter()
        .for_each(|v| h.observe(v));
    assert_eq!(
        (h.quantile(0.5), h.quantile(0.99)),
        (Some(15.0), Some(30.0))
    );
    let h = Histogram::linear(10.0, 10.0, 3);
    h.observe(15.0);
    assert_eq!((h.quantile(0.0), h.quantile(f64::NAN)), (Some(10.0), None));
    println!(
        "  edge cases: q above 1, no back-fill interval, NaN, repeated labels, bounds below zero"
    );
}
