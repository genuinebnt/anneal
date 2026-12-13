//! The integer core: two triangulations of 5000 random quads cover the same pixels exactly once, barycentric weights
//! sum to exactly 1, and Bresenham hits both ends with 8-connected steps.

use crate::corpus::Rng;
use crate::raster::{P, SUB, bresenham, coverage, edge, raster};

pub fn test_fill_rule() {
    let (w, h) = (64, 64);
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let (mut tested, mut tie_pixels) = (0, 0u32);
    for i in 0..5000 {
        let (cx, cy, r) = (
            20.0 + rng.f() * 24.0,
            20.0 + rng.f() * 24.0,
            3.0 + rng.f() * 14.0,
        );
        let mut ang: Vec<f64> = (0..4).map(|_| rng.f() * std::f64::consts::TAU).collect();
        ang.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // even-numbered quads sit on a half-pixel lattice so edges pass EXACTLY through pixel centres (worst case ties)
        let grid = if i % 2 == 0 { SUB / 2 } else { 1 };
        let q: Vec<P> = ang
            .iter()
            .map(|a| {
                let (x, y) = (
                    (cx + r * a.cos()) * SUB as f64,
                    (cy + r * a.sin()) * SUB as f64,
                );
                (
                    ((x / grid as f64).round() as i64) * grid,
                    ((y / grid as f64).round() as i64) * grid,
                )
            })
            .collect();
        let convex = (0..4).all(|k| edge(q[k], q[(k + 1) % 4], q[(k + 2) % 4]) > 0);
        if !convex {
            continue;
        }
        tested += 1;
        let d1 = coverage(&[[q[0], q[1], q[2]], [q[0], q[2], q[3]]], w, h);
        let d2 = coverage(&[[q[0], q[1], q[3]], [q[1], q[2], q[3]]], w, h);
        assert!(
            d1.iter().all(|&c| c <= 1),
            "pixel drawn twice along the shared edge"
        );
        assert_eq!(
            d1, d2,
            "the two triangulations of one quad must cover identical pixels (no gaps)"
        );
        // area oracle: covered pixel count is within the perimeter of the true area
        let area_px =
            (edge(q[0], q[1], q[2]) + edge(q[0], q[2], q[3])) as f64 / 2.0 / (SUB * SUB) as f64;
        let per: f64 = (0..4)
            .map(|k| {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                (((b.0 - a.0).pow(2) + (b.1 - a.1).pow(2)) as f64).sqrt() / SUB as f64
            })
            .sum();
        let n = d1.iter().filter(|&&c| c == 1).count() as f64;
        assert!(
            (n - area_px).abs() <= per + 2.0,
            "coverage {n} vs area {area_px}"
        );
        tie_pixels += (0..4)
            .map(|k| (q[k].0 % SUB == SUB / 2) as u32)
            .sum::<u32>();
        // split a triangle at an interior point into 3: must equal the whole triangle, exactly once each
        let (t0, t1, t2) = (q[0], q[1], q[2]);
        let (u, v) = (rng.f() * 0.5, rng.f() * 0.5);
        let pt = (
            t0.0 + ((t1.0 - t0.0) as f64 * u + (t2.0 - t0.0) as f64 * v) as i64,
            t0.1 + ((t1.1 - t0.1) as f64 * u + (t2.1 - t0.1) as f64 * v) as i64,
        );
        let whole = coverage(&[[t0, t1, t2]], w, h);
        let parts = coverage(&[[pt, t0, t1], [pt, t1, t2], [pt, t2, t0]], w, h);
        assert_eq!(whole, parts, "3-way split differs from the whole triangle");
    }
    assert!(tested > 3000, "too few valid quads: {tested}");
    println!(
        "fill rule: {tested} random convex quads, no gaps, no double-draws ({tie_pixels} lattice-aligned vertices)"
    );
}

pub fn test_barycentrics() {
    let t = [
        (10 * SUB + 37, 5 * SUB + 3),
        (60 * SUB + 200, 20 * SUB + 90),
        (25 * SUB + 5, 58 * SUB + 11),
    ];
    let mut n = 0;
    raster(t, 64, 64, |_, _, e, area| {
        assert_eq!(
            e[0] + e[1] + e[2],
            area,
            "edge functions must sum to the area exactly"
        );
        let s: f64 = e.iter().map(|&x| x as f64 / area as f64).sum();
        assert!((s - 1.0).abs() < 1e-12 && e.iter().all(|&x| x >= 0));
        n += 1;
    });
    assert!(n > 500);
    println!("barycentric weights: sum to exactly 1 on {n} pixels");
}

/// Bresenham sanity: endpoints included, 8-connected.
pub fn test_bresenham() {
    let mut pts = vec![];
    bresenham(2, 3, 40, -9, |x, y| pts.push((x, y)));
    assert_eq!(pts[0], (2, 3));
    assert_eq!(*pts.last().unwrap(), (40, -9));
    assert!(
        pts.windows(2)
            .all(|w| (w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1)
    );
}
