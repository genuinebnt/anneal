//! Lines and circles: Bresenham is 8-connected and hits both ends, Wu's coverage sums to 1, midpoint circles and
//! ellipses stay within a pixel of the true curve.

use crate::checks::Rng;
use crate::circles::{circle_points, ellipse_points};
use crate::lines::{bresenham, wu_line};

pub fn test_bresenham() {
    let mut rng = Rng(0xDEADBEEF12345);
    for _ in 0..3000 {
        let (x0, y0, x1, y1) = (
            rng.range(0.0, 64.0) as i32,
            rng.range(0.0, 64.0) as i32,
            rng.range(0.0, 64.0) as i32,
            rng.range(0.0, 64.0) as i32,
        );
        let pts = bresenham(x0, y0, x1, y1);
        assert_eq!(pts[0], (x0, y0));
        assert_eq!(*pts.last().unwrap(), (x1, y1));
        assert!(
            pts.windows(2).all(|w| (w[0].0 - w[1].0).abs() <= 1
                && (w[0].1 - w[1].1).abs() <= 1
                && w[0] != w[1]),
            "8-connected"
        );
        assert_eq!(pts.len() as i32, (x1 - x0).abs().max((y1 - y0).abs()) + 1);
        // brute force: for every pixel on the major axis pick the minor-axis pixel closest to the true line
        let (dx, dy) = ((x1 - x0) as f64, (y1 - y0) as f64);
        for &(x, y) in &pts {
            let near = if dx.abs() >= dy.abs() {
                let ty = y0 as f64
                    + if dx != 0.0 {
                        dy * (x - x0) as f64 / dx
                    } else {
                        0.0
                    };
                (0..64)
                    .min_by(|a, b| {
                        ((*a as f64 - ty).abs())
                            .partial_cmp(&(*b as f64 - ty).abs())
                            .unwrap()
                    })
                    .unwrap()
                    - y
            } else {
                let tx = x0 as f64 + dx * (y - y0) as f64 / dy;
                (0..64)
                    .min_by(|a, b| {
                        ((*a as f64 - tx).abs())
                            .partial_cmp(&(*b as f64 - tx).abs())
                            .unwrap()
                    })
                    .unwrap()
                    - x
            };
            assert!(
                near.abs() <= 1,
                "bresenham pixel is more than 1px from the brute-force closest pixel"
            );
        }
    }
    println!(
        "bresenham: 3000 random lines in all octants: 8-connected, endpoints hit, within 1px of brute force"
    );
}

pub fn test_wu() {
    let mut rng = Rng(77);
    for _ in 0..200 {
        let (a, b) = (
            (rng.range(2.0, 60.0), rng.range(2.0, 60.0)),
            (rng.range(2.0, 60.0), rng.range(2.0, 60.0)),
        );
        let steep = (b.1 - a.1).abs() > (b.0 - a.0).abs();
        let mut sums = std::collections::BTreeMap::new();
        wu_line(a.0, a.1, b.0, b.1, |x, y, c| {
            assert!((0.0..=1.0).contains(&c));
            *sums.entry(if steep { y } else { x }).or_insert(0.0) += c;
        });
        assert!(
            sums.values().all(|s: &f64| (s - 1.0).abs() < 1e-9),
            "Wu coverage per step must sum to 1"
        );
    }
    println!("wu: coverage of the two pixels per major step sums to 1 on 200 random lines");
}

pub fn test_circles() {
    for r in 1..60 {
        for (x, y) in circle_points(100, 100, r) {
            let d = (((x - 100).pow(2) + (y - 100).pow(2)) as f64).sqrt();
            assert!(
                (d - r as f64).abs() < 0.75,
                "circle r={r} pixel off by {}",
                d - r as f64
            );
        }
    }
    for (a, b) in [(40, 20), (20, 40), (55, 5), (7, 30), (30, 30)] {
        let pts = ellipse_points(0, 0, a, b);
        for &(x, y) in &pts {
            let g = ((x as f64 / a as f64).powi(2) + (y as f64 / b as f64).powi(2)).sqrt();
            assert!(
                (g - 1.0).abs() * (a.min(b) as f64) < 1.2,
                "ellipse {a}x{b} pixel ({x},{y}) off"
            );
        }
        assert!(
            pts.contains(&(a, 0))
                && pts.contains(&(0, b))
                && pts.contains(&(-a, 0))
                && pts.contains(&(0, -b)),
            "axis extremes"
        );
    }
    println!("midpoint circle (r=1..59) and ellipses stay within a pixel of the true curve");
}
