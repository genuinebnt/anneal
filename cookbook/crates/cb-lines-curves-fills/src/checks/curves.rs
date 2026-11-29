//! Curves and text: flattening stays within its tolerance, Catmull-Rom passes through its points and is C1, and the
//! font draws every glyph bit exactly once.

use crate::canvas::Canvas;
use crate::curves::{catmull_rom, cubic_deriv, decasteljau, flatten_curve, quad_to_cubic};
use crate::font::{draw_text, glyph, text_width};
use crate::lines::dist_seg;

pub fn test_curves() {
    let c = [(2.0, 2.0), (10.0, 90.0), (90.0, -30.0), (98.0, 60.0)];
    let mut prev = 0;
    for tol in [4.0, 1.0, 0.25, 0.05] {
        let poly = flatten_curve(c, tol);
        for i in 0..=2000 {
            let (p, _, _) = decasteljau(c, i as f64 / 2000.0);
            let d = poly
                .windows(2)
                .map(|w| dist_seg(p, w[0], w[1]))
                .fold(f64::MAX, f64::min);
            assert!(d <= tol, "curve point {d} from polyline exceeds tol {tol}");
        }
        assert!(
            poly.len() >= prev,
            "smaller tolerance gives at least as many segments"
        );
        prev = poly.len();
        println!(
            "  flatten tol={tol:<5} -> {:>3} segments (max deviation <= tol)",
            poly.len() - 1
        );
    }
    let (p, l, r) = decasteljau(c, 0.3);
    assert_eq!(l[3], p);
    assert_eq!(r[0], p);
    let (m, _, _) = decasteljau(l, 1.0);
    assert_eq!(m, p, "left half ends at the split point");
    let q = quad_to_cubic([(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)]);
    let (mid, _, _) = decasteljau(q, 0.5);
    assert!(
        (mid.0 - 5.0).abs() < 1e-12 && (mid.1 - 5.0).abs() < 1e-12,
        "quadratic midpoint is (p0+2p1+p2)/4"
    );
    let pts = [
        (0.0, 0.0),
        (10.0, 20.0),
        (25.0, 5.0),
        (40.0, 30.0),
        (60.0, 10.0),
    ];
    let segs = catmull_rom(&pts);
    for (i, s) in segs.iter().enumerate() {
        assert_eq!(s[0], pts[i]);
        assert_eq!(s[3], pts[i + 1], "spline passes through its control points");
        if i + 1 < segs.len() {
            let (d0, d1) = (cubic_deriv(*s, 1.0), cubic_deriv(segs[i + 1], 0.0));
            assert!(
                (d0.0 - d1.0).abs() < 1e-9 && (d0.1 - d1.1).abs() < 1e-9,
                "C1 continuity at joins"
            );
        }
    }
    println!("beziers: flatness tolerance holds; Catmull-Rom interpolates and is C1");
}

pub fn test_text() {
    let mut c = Canvas::new(80, 20, [0.0; 3]);
    let w = draw_text(&mut c, 1, 1, "AB 12", 1, [1.0; 3]);
    assert_eq!(w, text_width("AB 12", 1));
    let lit = c.px.iter().filter(|p| p[0] > 0.5).count() as u32;
    let want: u32 = "AB12"
        .chars()
        .map(|ch| glyph(ch).iter().map(|b| b.count_ones()).sum::<u32>())
        .sum();
    assert_eq!(lit, want, "every glyph bit is drawn exactly once");
    assert!(('A'..='Z').chain('0'..='9').all(|ch| glyph(ch) != [0; 7]) && glyph('a') == glyph('A'));
    println!("font: 5x7 glyphs render ({lit} lit pixels for \"AB12\")");
}
