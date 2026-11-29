//! Fractals: the cardioid/bulb shortcut changes no result, smooth colouring is continuous, and the L-systems have the
//! segment counts and shapes their rules promise.

use crate::fractals::{Seg, expand, fit, in_cardioid_or_bulb, julia, mandelbrot, turtle};

pub fn test_mandelbrot() {
    let mut saved = 0u64;
    let mut checked = 0;
    for j in 0..150 {
        for i in 0..200 {
            let (cx, cy) = (-2.2 + 3.0 * i as f64 / 200.0, -1.1 + 2.2 * j as f64 / 150.0);
            let (a, _) = mandelbrot(cx, cy, 300, true);
            let (b, _) = mandelbrot(cx, cy, 300, false);
            assert_eq!(a, b, "shortcut changed the result at c = ({cx}, {cy})");
            if in_cardioid_or_bulb(cx, cy) {
                saved += 300;
            }
            checked += 1;
        }
    }
    println!(
        "mandelbrot: cardioid/bulb shortcut identical to brute force on {checked} points (skips {saved} iterations)"
    );
    // smooth colouring: across a tiny step the integer count jumps by 1 but mu moves smoothly
    let (mut max_dn, mut max_dmu) = (0i64, 0.0f64);
    let mut prev = mandelbrot(0.5, 0.7, 500, true);
    for i in 1..4000 {
        let cur = mandelbrot(0.5 + i as f64 * 2e-5, 0.7, 500, true);
        max_dn = max_dn.max((cur.0 as i64 - prev.0 as i64).abs());
        max_dmu = max_dmu.max((cur.1 - prev.1).abs());
        prev = cur;
    }
    assert!(max_dn >= 1, "the integer count must show banding steps");
    assert!(
        max_dmu < 0.1,
        "smooth value is continuous across band edges: max step {max_dmu}"
    );
    println!(
        "smooth colouring: integer count jumps by {max_dn}, smooth value never moves more than {max_dmu:.4} per step"
    );
    let (n, mu) = julia(1.4, 1.2, (-0.8, 0.156), 200);
    assert!(n < 200 && mu > n as f64 - 4.0 && mu <= n as f64 + 2.0);
}

pub fn test_lsystems() -> Vec<(&'static str, Vec<Seg>)> {
    let koch = expand("F++F++F", &[('F', "F-F++F-F")], 4);
    assert_eq!(koch.matches('F').count(), 3 * 4usize.pow(4));
    let (ks, end) = turtle(&koch, 60.0);
    assert!(
        end.0.abs() < 1e-6 && end.1.abs() < 1e-6,
        "the Koch snowflake is a closed curve"
    );
    for (x0, y0, x1, y1) in fit(&ks, 133, 100, 4.0) {
        assert!(
            (0..133).contains(&x0)
                && (0..133).contains(&x1)
                && (0..100).contains(&y0)
                && (0..100).contains(&y1),
            "auto-fit stays on canvas"
        );
    }
    let dragon = expand("FX", &[('X', "X+YF+"), ('Y', "-FX-Y")], 11);
    assert_eq!(
        dragon.matches('F').count(),
        1 << 11,
        "dragon curve has 2^n segments"
    );
    let (ds, _) = turtle(&dragon, 90.0);
    let plant = expand("X", &[('X', "F+[[X]-X]-F[-FX]+X"), ('F', "FF")], 5);
    let (ps, _) = turtle(&plant, 25.0);
    assert!(plant.matches('[').count() == plant.matches(']').count() && ps.len() > 500);
    println!(
        "l-systems: koch {} segments (closed), dragon {} segments, plant {} segments",
        ks.len(),
        ds.len(),
        ps.len()
    );
    vec![("koch", ks), ("dragon", ds), ("plant", ps)]
}
