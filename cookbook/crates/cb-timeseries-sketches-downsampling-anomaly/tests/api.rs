//! The public API, used the way a reader would use it: feed a sketch or a detector a series, read the answer.

use timeseries_sketches_downsampling_anomaly::{
    DdSketch, TDigest, cusum_alarms, lttb, mean, median, minmax, pelt,
};

#[test]
fn downsample_a_chart_series_and_keep_the_spike() {
    let mut data: Vec<(f64, f64)> = (0..1000).map(|i| (i as f64, 0.0)).collect();
    data[617].1 = 25.0;
    assert!(lttb(&data, 50).contains(&617));
    let ys: Vec<f64> = data.iter().map(|p| p.1).collect();
    assert!(minmax(&ys, 25).contains(&617));
}

#[test]
fn latency_percentiles_from_two_shards() {
    let (mut a, mut b) = (
        DdSketch::new(0.01, usize::MAX),
        DdSketch::new(0.01, usize::MAX),
    );
    let mut td = TDigest::new(100.0);
    for ms in 1..=10_000 {
        let x = ms as f64 / 10.0;
        if ms % 2 == 0 {
            a.add(x)
        } else {
            b.add(x)
        }
        td.add(x);
    }
    a.merge(&b);
    let p99 = a.quantile(0.99).unwrap();
    assert!((p99 - 990.0).abs() / 990.0 <= 0.01, "p99 {p99}");
    assert!((td.quantile(0.99) - 990.0).abs() < 5.0);
}

#[test]
fn alert_on_a_level_shift_and_locate_it() {
    let x: Vec<f64> = (0..300).map(|i| if i < 200 { 0.0 } else { 3.0 }).collect();
    assert!(
        cusum_alarms(&x, 0.0, 1.0, 0.5, 5.0)
            .first()
            .is_some_and(|&a| (200..205).contains(&a))
    );
    assert_eq!(pelt(&x, 10.0).1, vec![200]);
}

#[test]
fn the_statistics_helpers() {
    assert_eq!(median(&[5.0, 1.0, 3.0]), 3.0);
    assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
    assert_eq!(mean(&[1.0, 2.0, 6.0]), 3.0);
}
