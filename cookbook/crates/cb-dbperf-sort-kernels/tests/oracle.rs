use dbperf_sort::keys::*;
use dbperf_sort::merge::*;
use dbperf_sort::radix::lsd_u64;
use dbperf_sort::topk;
use perf_measure::rng::Rng;

fn rows(n: usize, seed: u64) -> Vec<Row> {
    let mut r = Rng(seed);
    (0..n)
        .map(|_| {
            let s: String = (0..r.below(5)).map(|_| *r.pick(&['a', 'b', '\0', 'z'])).collect();
            Row {
                a: r.below(6) as i64 - 3,
                b: match r.below(6) {
                    0 => None,
                    1 => Some(-0.0),
                    2 => Some(0.0),
                    _ => Some((r.below(9) as f64 - 4.0) / 2.0),
                },
                s,
            }
        })
        .collect()
}

#[test]
fn every_key_encoding_orders_rows_like_the_comparator() {
    for seed in 0..20 {
        let r = rows(300, seed);
        let want = sort_comparator(&r);
        assert_eq!(sort_bytes(&r), want, "bytes, seed {seed}");
        assert_eq!(sort_packed(&r), want, "packed, seed {seed}");
    }
}

#[test]
fn escaping_keeps_a_string_with_a_nul_before_its_longer_neighbour() {
    let mk = |s: &str| Row { a: 0, b: None, s: s.to_string() };
    let (x, y) = (mk("a"), mk("a\0b"));
    assert_eq!(compare(&x, &y), std::cmp::Ordering::Less);
    assert!(encode(&x) < encode(&y));
    // and a prefix must sort before its extension
    assert!(encode(&mk("")) < encode(&mk("\0")));
}

#[test]
fn radix_equals_std_for_every_range_and_size() {
    for &n in &[0usize, 1, 2, 3, 255, 1000, 5000] {
        for &bits in &[1u32, 8, 9, 16, 40, 64] {
            let mut r = Rng(n as u64 * 7 + bits as u64);
            let src: Vec<u64> = (0..n).map(|_| if bits == 64 { r.next_u64() } else { r.below(1u64 << bits) }).collect();
            let mut want = src.clone();
            want.sort_unstable();
            let mut got = src.clone();
            lsd_u64(&mut got);
            assert_eq!(got, want, "n {n} bits {bits}");
        }
    }
}

#[test]
fn radix_skips_passes_over_constant_bytes() {
    let mut v: Vec<u64> = (0..1000).map(|i| (i * 31) % 256).collect();
    assert_eq!(lsd_u64(&mut v), 1);
    let mut w: Vec<u64> = (0..1000).map(|i| i * 97).collect();
    assert_eq!(lsd_u64(&mut w), 3);
    let mut same = vec![5u64; 100];
    assert_eq!(lsd_u64(&mut same), 0);
}

#[test]
fn both_merges_equal_sorting_the_concatenation() {
    for k in 0..70usize {
        let mut r = Rng(k as u64 + 1);
        let runs: Vec<Vec<u64>> = (0..k)
            .map(|_| {
                let len = if r.below(4) == 0 { 0 } else { r.below(40) as usize };
                let mut v: Vec<u64> = (0..len).map(|_| r.below(50)).collect();
                v.sort_unstable();
                v
            })
            .collect();
        let mut want: Vec<u64> = runs.concat();
        want.sort_unstable();
        assert_eq!(merge_heap(&runs), want, "heap k {k}");
        assert_eq!(merge_loser(&runs), want, "loser k {k}");
    }
}

#[test]
fn loser_tree_handles_max_values() {
    let runs = vec![vec![1, u64::MAX], vec![u64::MAX], vec![]];
    assert_eq!(merge_loser(&runs), vec![1, u64::MAX, u64::MAX]);
}

#[test]
fn top_k_methods_agree_including_edges() {
    let mut r = Rng(11);
    for &n in &[0usize, 1, 5, 100, 20_000] {
        let v: Vec<u64> = (0..n).map(|_| r.below(500)).collect();
        for &k in &[0usize, 1, 3, 100, 30_000] {
            let want = topk::full(&v, k);
            assert_eq!(topk::heap(&v, k), want, "heap n {n} k {k}");
            assert_eq!(topk::partial(&v, k), want, "partial n {n} k {k}");
            assert_eq!(topk::sample_filter(&v, k), want, "sample n {n} k {k}");
        }
    }
}

#[test]
fn every_two_way_merge_and_the_cascade_equal_sorting() {
    let mut r = Rng(31);
    // Lengths around the 4-key block of the NEON kernel, and key ranges that force ties and the extremes.
    let lens = [0usize, 1, 3, 4, 5, 7, 8, 9, 12, 16, 17, 100, 1003];
    for &la in &lens {
        for &lb in &lens {
            for range in [1u64, 4, 1 << 40, u64::MAX] {
                let mut run = |n: usize| {
                    let mut v: Vec<u64> = (0..n).map(|i| if i % 9 == 8 { u64::MAX } else { r.below(range) }).collect();
                    v.sort_unstable();
                    v
                };
                let (a, b) = (run(la), run(lb));
                let mut want = [a.clone(), b.clone()].concat();
                want.sort_unstable();
                for (name, kernel) in merge2_kernels() {
                    let mut out = vec![7u64]; // a kernel appends
                    kernel(&a, &b, &mut out);
                    assert_eq!(out[1..], want[..], "{name} {la}+{lb} range {range}");
                    assert_eq!(out[0], 7);
                }
            }
        }
    }
    for k in 0..40usize {
        let runs: Vec<Vec<u64>> = (0..k)
            .map(|i| {
                let mut v: Vec<u64> = (0..(i * 7) % 23).map(|_| r.below(1000)).collect();
                v.sort_unstable();
                v
            })
            .collect();
        let mut want = runs.concat();
        want.sort_unstable();
        for (name, kernel) in merge2_kernels() {
            assert_eq!(merge_cascade(&runs, kernel), want, "{name} cascade of {k}");
        }
    }
}
