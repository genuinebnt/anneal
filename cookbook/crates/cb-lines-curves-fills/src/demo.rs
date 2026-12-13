//! The demo the binary runs: every check in the old order, then a composite of six labelled panels, saved to the
//! gallery and previewed in the terminal.

use crate::canvas::{Canvas, Pt, Rgb};
use crate::checks::{
    test_bresenham, test_circles, test_curves, test_fills, test_sdf, test_text, test_wu,
};
use crate::circles::{circle_points, ellipse_points};
use crate::curves::{catmull_rom, flatten_curve};
use crate::fills::{Rule, fill_polygon, flood_fill, sd_box, sd_circle, sd_segment, smin};
use crate::font::draw_text;
use crate::image::{ascii_preview, save_image};
use crate::lines::{bresenham, thick_line, wu_line};

// ---------- composite ----------
fn panel(c: &mut Canvas, ox: i32, oy: i32, title: &str) {
    for x in 0..133 {
        c.put(ox + x, oy, [0.25, 0.27, 0.33]);
        c.put(ox + x, oy + 149, [0.25, 0.27, 0.33]);
    }
    for y in 0..150 {
        c.put(ox, oy + y, [0.25, 0.27, 0.33]);
        c.put(ox + 132, oy + y, [0.25, 0.27, 0.33]);
    }
    draw_text(c, ox + 4, oy + 4, title, 1, [0.9, 0.9, 0.6]);
}

fn composite() -> Canvas {
    let mut c = Canvas::new(400, 300, [0.07, 0.08, 0.11]);
    let hue = |i: usize, n: usize| -> Rgb {
        let h = i as f32 / n as f32 * 6.0;
        let f = |k: f32| (((h + k) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        [f(0.0), f(4.0), f(2.0)]
    };
    // 1: lines
    let (ox, oy) = (0, 0);
    panel(&mut c, ox, oy, "LINES");
    let ctr = (ox as f64 + 66.0, oy as f64 + 85.0);
    for i in 0..24 {
        let a = i as f64 * std::f64::consts::TAU / 24.0;
        let (ex, ey) = (ctr.0 + 55.0 * a.cos(), ctr.1 + 55.0 * a.sin());
        if i % 2 == 0 {
            for (x, y) in bresenham(ctr.0 as i32, ctr.1 as i32, ex as i32, ey as i32) {
                c.put(x, y, hue(i, 24));
            }
        } else {
            wu_line(ctr.0, ctr.1, ex, ey, |x, y, cov| {
                c.blend(x, y, hue(i, 24), cov)
            });
        }
    }
    // 2: circles + thick
    let (ox, oy) = (133, 0);
    panel(&mut c, ox, oy, "CIRCLES");
    for (x, y) in circle_points(ox + 45, oy + 55, 30) {
        c.put(x, y, [0.4, 0.9, 0.6]);
    }
    for (x, y) in ellipse_points(ox + 66, oy + 55, 55, 20) {
        c.put(x, y, [0.9, 0.7, 0.3]);
    }
    let zig = [
        (10.0, 130.0),
        (35.0, 100.0),
        (60.0, 135.0),
        (85.0, 100.0),
        (120.0, 130.0),
    ];
    for (i, w) in zig.windows(2).enumerate() {
        thick_line(
            &mut c,
            (ox as f64 + w[0].0, oy as f64 + w[0].1 - 10.0),
            (ox as f64 + w[1].0, oy as f64 + w[1].1 - 10.0),
            4.0 - i as f64 * 0.7,
            hue(i * 3 + 1, 12),
        );
    }
    // 3: polygons
    let (ox, oy) = (266, 0);
    panel(&mut c, ox, oy, "EVEN-ODD / NONZERO");
    for (k, rule) in [Rule::EvenOdd, Rule::NonZero].into_iter().enumerate() {
        let (cx, cy) = (ox as f64 + 34.0 + 65.0 * k as f64, oy as f64 + 85.0);
        let star: Vec<Pt> = (0..5)
            .map(|i| {
                let a = (i * 2) as f64 * std::f64::consts::TAU / 5.0 - 1.57;
                (cx + 30.0 * a.cos(), cy + 30.0 * a.sin())
            })
            .collect();
        fill_polygon(&star, rule, |y, x0, x1| {
            for x in x0..=x1 {
                c.put(
                    x,
                    y,
                    if k == 0 {
                        [0.9, 0.4, 0.5]
                    } else {
                        [0.4, 0.6, 0.95]
                    },
                );
            }
        });
    }
    // 4: curves
    let (ox, oy) = (0, 150);
    panel(&mut c, ox, oy, "BEZIER / CATMULL-ROM");
    let off = |p: Pt| (p.0 + ox as f64, p.1 + oy as f64);
    let cub = [
        off((8.0, 70.0)),
        off((30.0, 15.0)),
        off((95.0, 120.0)),
        off((125.0, 40.0)),
    ];
    for w in cub.windows(2) {
        for (x, y) in bresenham(w[0].0 as i32, w[0].1 as i32, w[1].0 as i32, w[1].1 as i32) {
            c.put(x, y, [0.3, 0.3, 0.4]);
        }
    }
    let poly = flatten_curve(cub, 0.3);
    for w in poly.windows(2) {
        wu_line(w[0].0, w[0].1, w[1].0, w[1].1, |x, y, cov| {
            c.blend(x, y, [0.95, 0.85, 0.3], cov)
        });
    }
    let pts: Vec<Pt> = [
        (10.0, 140.0),
        (35.0, 100.0),
        (60.0, 135.0),
        (90.0, 95.0),
        (124.0, 130.0),
    ]
    .iter()
    .map(|&p| off(p))
    .collect();
    for s in catmull_rom(&pts) {
        let f = flatten_curve(s, 0.3);
        for w in f.windows(2) {
            wu_line(w[0].0, w[0].1, w[1].0, w[1].1, |x, y, cov| {
                c.blend(x, y, [0.4, 0.9, 0.9], cov)
            });
        }
    }
    for p in &pts {
        for (x, y) in circle_points(p.0 as i32, p.1 as i32, 2) {
            c.put(x, y, [1.0, 0.4, 0.4]);
        }
    }
    // 5: SDF blob
    let (ox, oy) = (133, 150);
    panel(&mut c, ox, oy, "SDF SMOOTH UNION");
    for y in 14..148 {
        for x in 2..131 {
            let p = (x as f64, y as f64);
            let d = smin(
                smin(
                    sd_circle(p, (45.0, 70.0), 22.0),
                    sd_box(p, (82.0, 85.0), (20.0, 14.0)),
                    24.0,
                ),
                sd_segment(p, (30.0, 120.0), (100.0, 40.0), 4.0),
                12.0,
            );
            let col: Rgb = if d < 0.0 {
                [0.9, 0.55 + 0.002 * (-d as f32).min(40.0), 0.25]
            } else {
                let b = 0.5 + 0.5 * (d * 0.6).cos();
                [
                    0.15 + 0.2 * b as f32,
                    0.2 + 0.25 * b as f32,
                    0.4 + 0.3 * b as f32,
                ]
            };
            let edge = (1.0 - d.abs()).clamp(0.0, 1.0);
            c.put(ox + x, oy + y, col);
            c.blend(ox + x, oy + y, [1.0; 3], edge);
        }
    }
    // 6: flood fill + text
    let (ox, oy) = (266, 150);
    panel(&mut c, ox, oy, "FLOOD FILL + FONT");
    for (x, y) in circle_points(ox + 38, oy + 55, 26) {
        c.put(x, y, [1.0; 3]);
    }
    for w in [(70, 30), (120, 30), (120, 80), (70, 80), (95, 55), (70, 30)].windows(2) {
        for (x, y) in bresenham(ox + w[0].0, oy + w[0].1, ox + w[1].0, oy + w[1].1) {
            c.put(x, y, [1.0; 3]);
        }
    }
    flood_fill(&mut c, ox + 38, oy + 55, [0.3, 0.7, 0.4], false);
    flood_fill(&mut c, ox + 98, oy + 40, [0.8, 0.4, 0.3], false);
    draw_text(&mut c, ox + 8, oy + 100, "WORKFLOWS", 2, [0.95, 0.95, 1.0]);
    draw_text(
        &mut c,
        ox + 8,
        oy + 122,
        "5X7 FONT 0123",
        1,
        [0.6, 0.8, 1.0],
    );
    c
}

/// Run every check, then draw and save the composite. This is the old `main`.
pub fn run() {
    println!("== 2D drawing primitives ==");
    test_bresenham();
    test_wu();
    test_circles();
    test_fills();
    test_curves();
    test_sdf();
    test_text();
    let c = composite();
    let rgb = c.to_rgb8();
    assert!(
        c.px.iter().filter(|p| **p != [0.07, 0.08, 0.11]).count() > 5000,
        "composite has content"
    );
    save_image("r254_primitives", c.w, c.h, &rgb);
    ascii_preview(c.w, c.h, &rgb, 80);
    println!("all drawing-primitive assertions passed");
}
