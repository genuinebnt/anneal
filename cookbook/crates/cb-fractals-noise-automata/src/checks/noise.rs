//! Noise: bounded, deterministic from the seed, continuous, zero (or the lattice value) at lattice points; Worley's
//! 3x3 search equals a wider one.

use crate::noise::{Noise, Rng, hash2};

pub fn test_noise() {
    let (a, b) = (Noise { seed: 1 }, Noise { seed: 2 });
    let mut r = Rng(31337);
    let (mut diff_seeds, mut max_slope, mut max_fbm_slope) = (0, 0.0f64, 0.0f64);
    for _ in 0..50_000 {
        let (x, y) = (r.f() * 200.0 - 100.0, r.f() * 200.0 - 100.0);
        let (p, q) = (a.perlin(x, y), a.value(x, y));
        assert!(
            p.abs() <= std::f64::consts::FRAC_1_SQRT_2 + 1e-12,
            "perlin bounded: {p}"
        );
        assert!((0.0..=1.0).contains(&q), "value noise in [0,1]");
        assert_eq!(
            p,
            Noise { seed: 1 }.perlin(x, y),
            "deterministic from the seed"
        );
        if (p - b.perlin(x, y)).abs() > 1e-9 {
            diff_seeds += 1;
        }
        let d = 1e-3;
        max_slope = max_slope.max((a.perlin(x + d, y + d) - p).abs() / (d * 2f64.sqrt()));
        max_fbm_slope =
            max_fbm_slope.max((a.fbm(x + d, y + d, 5) - a.fbm(x, y, 5)).abs() / (d * 2f64.sqrt()));
        assert!(a.fbm(x, y, 6).abs() <= std::f64::consts::FRAC_1_SQRT_2 + 1e-12);
    }
    assert!(diff_seeds > 49_000, "different seeds give different fields");
    assert!(
        max_slope < 3.0 && max_fbm_slope < 12.0,
        "nearby points give nearby values (slopes {max_slope:.2}, {max_fbm_slope:.2})"
    );
    for (i, j) in [(0.0, 0.0), (3.0, -7.0), (12.0, 5.0)] {
        assert!(
            a.perlin(i, j).abs() < 1e-12,
            "gradient noise is 0 at lattice points"
        );
    }
    let lat = (hash2(5, 9, 1 ^ 0x55) >> 11) as f64 / (1u64 << 53) as f64;
    assert!(
        (a.value(5.0, 9.0) - lat).abs() < 1e-12,
        "value noise equals the lattice value there"
    );
    println!(
        "noise: bounded, deterministic, continuous (max slope perlin {max_slope:.2}, fbm {max_fbm_slope:.2}) over 50k points"
    );
    // worley: 3x3 search equals a wider brute-force search for F1
    let (mut f2_ok, n) = (0, 3000);
    for _ in 0..n {
        let (x, y) = (r.f() * 50.0, r.f() * 50.0);
        let (f1, f2) = a.worley(x, y);
        let (g1, g2) = a.worley_r(x, y, 3);
        assert!(
            (f1 - g1).abs() < 1e-12 && f1 <= f2,
            "F1 from the 3x3 neighbourhood is exact"
        );
        if (f2 - g2).abs() < 1e-12 {
            f2_ok += 1;
        }
    }
    println!(
        "worley: F1 exact on {n} points; F2 matches wide search on {:.1}%",
        100.0 * f2_ok as f64 / n as f64
    );
}
