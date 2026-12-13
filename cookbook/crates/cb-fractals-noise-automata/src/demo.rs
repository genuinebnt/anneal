//! The demo the binary runs: every check in the old order, then a 3x3 mosaic of the results, saved to the gallery and
//! previewed in the terminal.

use crate::automata::eca_run;
use crate::checks::{
    DEMO_SEED, contour_field, test_gray_scott, test_life_and_eca, test_lsystems, test_mandelbrot,
    test_marching, test_noise,
};
use crate::contours::{edge_point, marching_squares};
use crate::fractals::{fit, julia, mandelbrot};
use crate::image::{Pane, ascii_preview, palette, save_image};
use crate::noise::Noise;

/// Run every check, then draw and save the mosaic. This is the old `main`.
pub fn run() {
    println!("== generative graphics ==");
    test_mandelbrot();
    test_noise();
    let ls = test_lsystems();
    test_life_and_eca();
    let gs = test_gray_scott();
    let noise = Noise { seed: DEMO_SEED };
    test_marching(&noise);

    // mosaic: 3x3 panes of 133x100
    let (pw, ph) = (133usize, 100usize);
    let mut panes: Vec<Pane> = vec![];
    // 1 mandelbrot
    let mut p = Pane::new(pw, ph);
    for y in 0..ph {
        for x in 0..pw {
            let (cx, cy) = (
                -2.2 + 3.0 * x as f64 / pw as f64,
                -1.13 + 2.26 * y as f64 / ph as f64,
            );
            let (n, mu) = mandelbrot(cx, cy, 200, true);
            p.px[y * pw + x] = if n >= 200 {
                [0, 0, 0]
            } else {
                palette(mu * 0.03, [0.0, 0.1, 0.2])
            };
        }
    }
    panes.push(p);
    // 2 julia
    let mut p = Pane::new(pw, ph);
    for y in 0..ph {
        for x in 0..pw {
            let (zx, zy) = (
                -1.6 + 3.2 * x as f64 / pw as f64,
                -1.2 + 2.4 * y as f64 / ph as f64,
            );
            let (n, mu) = julia(zx, zy, (-0.8, 0.156), 200);
            p.px[y * pw + x] = if n >= 200 {
                [0, 0, 0]
            } else {
                palette(mu * 0.04 + 0.5, [0.0, 0.33, 0.67])
            };
        }
    }
    panes.push(p);
    // 3 perlin fbm terrain colours
    let mut p = Pane::new(pw, ph);
    for y in 0..ph {
        for x in 0..pw {
            let v = noise.fbm(x as f64 * 0.04, y as f64 * 0.04, 5) * 1.4 + 0.5;
            p.px[y * pw + x] = if v < 0.42 {
                [20, 50, (110.0 + 200.0 * v) as u8]
            } else if v < 0.5 {
                [210, 195, 140]
            } else if v < 0.75 {
                [40, (90.0 + 160.0 * (v - 0.5)) as u8, 50]
            } else {
                let g = (150.0 + 200.0 * (v - 0.75)).min(255.0) as u8;
                [g, g, g]
            };
        }
    }
    panes.push(p);
    // 4 worley
    let mut p = Pane::new(pw, ph);
    for y in 0..ph {
        for x in 0..pw {
            let (f1, f2) = noise.worley(x as f64 / 14.0, y as f64 / 14.0);
            let e = (f2 - f1 * 1.0).clamp(0.0, 1.0);
            let c = palette(f1 * 0.5, [0.55, 0.65, 0.8]);
            let k = (e * 3.0).min(1.0);
            p.px[y * pw + x] = c.map(|v| (v as f64 * k) as u8);
        }
    }
    panes.push(p);
    // 5 koch, 6 plant
    for (name, col) in [("koch", [120, 200, 255]), ("plant", [110, 220, 110])] {
        let mut p = Pane::new(pw, ph);
        let segs = &ls.iter().find(|s| s.0 == name).unwrap().1;
        for (x0, y0, x1, y1) in fit(segs, pw as i32, ph as i32, 4.0) {
            p.line((x0, y0), (x1, y1), col);
        }
        panes.push(p);
    }
    // 7 rule 30 | rule 90
    let mut p = Pane::new(pw, ph);
    for (k, rule) in [30u8, 90].into_iter().enumerate() {
        let rows = eca_run(2 * ph + 3, ph, rule);
        for (y, row) in rows.iter().enumerate() {
            for x in 0..pw / 2 {
                if row[ph + 1 - pw / 4 + x] == 1 {
                    p.put(
                        (k * (pw / 2) + x) as i32,
                        y as i32,
                        if k == 0 {
                            [255, 180, 80]
                        } else {
                            [140, 160, 255]
                        },
                    );
                }
            }
        }
    }
    panes.push(p);
    // 8 gray-scott
    let mut p = Pane::new(pw, ph);
    for y in 0..ph {
        for x in 0..pw {
            let (gx, gy) = ((x * 64 / pw).min(63), (y * 64 / ph).min(63));
            p.px[y * pw + x] = palette(0.65 - gs.v[gy * 64 + gx] * 1.2, [0.0, 0.1, 0.2]);
        }
    }
    panes.push(p);
    // 9 marching squares
    let (w, h) = (34, 26);
    let f = contour_field(&noise, w, h);
    let mut p = Pane::new(pw, ph);
    for (iso, col) in [
        (-0.1, [60, 90, 200]),
        (0.0, [90, 200, 240]),
        (0.15, [250, 230, 120]),
    ] {
        let c = marching_squares(&f, w, h, iso);
        for (a, b) in &c.segs {
            let (pa, pb) = (edge_point(*a, &f, w, iso), edge_point(*b, &f, w, iso));
            p.line(
                ((pa.0 * 4.0) as i32 - 2, (pa.1 * 4.0) as i32 - 2),
                ((pb.0 * 4.0) as i32 - 2, (pb.1 * 4.0) as i32 - 2),
                col,
            );
        }
    }
    panes.push(p);

    let (w, h) = (399usize, 300usize);
    let mut rgb = vec![0u8; w * h * 3];
    for (i, p) in panes.iter().enumerate() {
        let (ox, oy) = ((i % 3) * pw, (i / 3) * ph);
        for y in 0..ph {
            for x in 0..pw {
                let (px, o) = (p.px[y * pw + x], ((oy + y) * w + ox + x) * 3);
                // thin separators between panes
                rgb[o..o + 3].copy_from_slice(&if x == 0 || y == 0 { [40, 44, 56] } else { px });
            }
        }
    }
    assert!(rgb.iter().any(|&b| b > 200) && panes.len() == 9);
    println!(
        "mosaic: mandelbrot | julia | perlin fBm || worley | koch | plant || rule 30/90 | gray-scott | contours"
    );
    save_image("r256_mosaic", w, h, &rgb);
    ascii_preview(w, h, &rgb, 90);
    println!("all generative-graphics assertions passed");
}
