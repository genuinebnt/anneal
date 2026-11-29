//! Fills: flood fill on a big canvas and across a diagonal wall, scanline polygons against ray-casting and winding
//! oracles, and the signed distance fields.

use crate::canvas::{Canvas, Pt};
use crate::checks::Rng;
use crate::circles::circle_points;
use crate::fills::{Rule, fill_polygon, flood_fill, oracle, sd_box, sd_circle, sd_segment, smin};
use crate::lines::bresenham;

pub fn test_fills() {
    // big canvas, explicit stack: no recursion
    let mut big = Canvas::new(400, 300, [0.0; 3]);
    assert_eq!(flood_fill(&mut big, 0, 0, [1.0, 1.0, 1.0], false), 120_000);
    // 4- vs 8-connectivity across a diagonal wall
    let mut c4 = Canvas::new(64, 64, [0.0; 3]);
    for (x, y) in bresenham(0, 0, 63, 63) {
        c4.put(x, y, [1.0, 0.0, 0.0]);
    }
    let mut c8 = Canvas {
        w: 64,
        h: 64,
        px: c4.px.clone(),
    };
    let n4 = flood_fill(&mut c4, 40, 2, [0.0, 1.0, 0.0], false);
    let n8 = flood_fill(&mut c8, 40, 2, [0.0, 1.0, 0.0], true);
    assert_eq!(
        n4,
        64 * 63 / 2,
        "4-connected fill stays on one side of the diagonal"
    );
    assert_eq!(
        n8,
        64 * 64 - 64,
        "8-connected fill leaks through the diagonal wall"
    );
    // midpoint circle outline: 4-fill stays inside, 8-fill leaks
    let mut cc = Canvas::new(100, 100, [0.0; 3]);
    for (x, y) in circle_points(50, 50, 30) {
        cc.put(x, y, [1.0; 3]);
    }
    let mut cc8 = Canvas {
        w: 100,
        h: 100,
        px: cc.px.clone(),
    };
    let inside = flood_fill(&mut cc, 50, 50, [0.0, 0.0, 1.0], false);
    let leaked = flood_fill(&mut cc8, 50, 50, [0.0, 0.0, 1.0], true);
    assert!(
        inside < (std::f64::consts::PI * 31.0 * 31.0) as usize && leaked > 5000,
        "4-fill {inside}, 8-fill {leaked}"
    );
    println!(
        "flood fill: 400x300 fill ok; diagonal wall 4-conn {n4} px vs 8-conn {n8} px; circle 4-conn {inside} vs 8-conn {leaked}"
    );

    // scanline polygon fill vs oracles on 10k random points
    let mut rng = Rng(4242);
    let (mut checked, mut inside_cnt) = (0, 0);
    for k in 0..100 {
        let n = 4 + (k % 6);
        let poly: Vec<Pt> = (0..n)
            .map(|_| (rng.range(4.0, 60.0), rng.range(4.0, 60.0)))
            .collect();
        for rule in [Rule::EvenOdd, Rule::NonZero] {
            let mut mask = vec![false; 64 * 64];
            fill_polygon(&poly, rule, |y, x0, x1| {
                for x in x0..=x1 {
                    assert!(!mask[(y * 64 + x) as usize], "pixel filled twice");
                    mask[(y * 64 + x) as usize] = true;
                }
            });
            for _ in 0..50 {
                let (px, py) = (rng.range(0.0, 64.0) as i32, rng.range(0.0, 64.0) as i32);
                let want = oracle(&poly, (px as f64 + 0.5, py as f64 + 0.5), rule);
                assert_eq!(
                    mask[(py * 64 + px) as usize],
                    want,
                    "scanline fill disagrees with oracle at ({px},{py})"
                );
                checked += 1;
                inside_cnt += want as usize;
            }
        }
    }
    // the pentagram: centre is inside under non-zero, a hole under even-odd
    let star: Vec<Pt> = (0..5)
        .map(|i| {
            let a = (i * 2) as f64 * std::f64::consts::TAU / 5.0 - 1.57;
            (50.0 + 40.0 * a.cos(), 50.0 + 40.0 * a.sin())
        })
        .collect();
    assert!(
        oracle(&star, (50.0, 50.0), Rule::NonZero) && !oracle(&star, (50.0, 50.0), Rule::EvenOdd)
    );
    println!(
        "polygon fill: {checked} random points agree with ray-casting / winding oracles ({inside_cnt} inside)"
    );
}

pub fn test_sdf() {
    let mut rng = Rng(9);
    assert!(
        (sd_circle((5.0, 0.0), (0.0, 0.0), 2.0) - 3.0).abs() < 1e-12
            && sd_circle((0.0, 0.0), (0.0, 0.0), 2.0) == -2.0
    );
    assert!(
        sd_box((0.0, 0.0), (0.0, 0.0), (2.0, 1.0)) == -1.0
            && (sd_box((5.0, 5.0), (0.0, 0.0), (2.0, 1.0)) - 5.0).abs() < 1e-12
    );
    assert!((sd_segment((0.0, 3.0), (-5.0, 0.0), (5.0, 0.0), 1.0) - 2.0).abs() < 1e-12);
    for _ in 0..10_000 {
        let (a, b, k) = (
            rng.range(-10.0, 10.0),
            rng.range(-10.0, 10.0),
            rng.range(0.1, 5.0),
        );
        let s = smin(a, b, k);
        assert!(
            s <= a.min(b) + 1e-12
                && s >= a.min(b) - k / 4.0 - 1e-12
                && (s - smin(b, a, k)).abs() < 1e-12
        );
        if (a - b).abs() >= k {
            assert!((s - a.min(b)).abs() < 1e-12, "far apart: plain min");
        }
    }
    println!("sdf: circle/box/segment values and smooth-min bounds verified on 10k random pairs");
}
