//! Lines: Bresenham's integer walk, Xiaolin Wu's anti-aliased line (two pixels per step, coverage summing to 1), and
//! thick lines as a capsule: every pixel within `r` of the segment.

use crate::canvas::{Canvas, Pt, Rgb};

pub(crate) fn bresenham(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let (mut x, mut y, mut err) = (x0, y0, dx + dy);
    let mut out = vec![];
    loop {
        out.push((x, y));
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

/// Xiaolin Wu: calls plot(x, y, coverage). Two pixels per major-axis step; the pair sums to 1.
pub(crate) fn wu_line(
    mut x0: f64,
    mut y0: f64,
    mut x1: f64,
    mut y1: f64,
    mut plot: impl FnMut(i32, i32, f64),
) {
    let steep = (y1 - y0).abs() > (x1 - x0).abs();
    if steep {
        std::mem::swap(&mut x0, &mut y0);
        std::mem::swap(&mut x1, &mut y1);
    }
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
        std::mem::swap(&mut y0, &mut y1);
    }
    let grad = if x1 > x0 { (y1 - y0) / (x1 - x0) } else { 0.0 };
    for x in x0.round() as i32..=x1.round() as i32 {
        let y = y0 + grad * (x as f64 - x0);
        let (fy, f) = (y.floor(), y - y.floor());
        for (yy, cov) in [(fy as i32, 1.0 - f), (fy as i32 + 1, f)] {
            if steep {
                plot(yy, x, cov)
            } else {
                plot(x, yy, cov)
            }
        }
    }
}

pub(crate) fn dist_seg(p: Pt, a: Pt, b: Pt) -> f64 {
    let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let l2 = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if l2 > 0.0 {
        ((ap.0 * ab.0 + ap.1 * ab.1) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((ap.0 - t * ab.0).powi(2) + (ap.1 - t * ab.1).powi(2)).sqrt()
}

/// Thick line with round caps: coverage from the capsule SDF, 1-pixel soft edge.
pub(crate) fn thick_line(c: &mut Canvas, a: Pt, b: Pt, r: f64, col: Rgb) {
    let (x0, x1) = (
        (a.0.min(b.0) - r - 2.0).floor() as i32,
        (a.0.max(b.0) + r + 2.0).ceil() as i32,
    );
    let (y0, y1) = (
        (a.1.min(b.1) - r - 2.0).floor() as i32,
        (a.1.max(b.1) + r + 2.0).ceil() as i32,
    );
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = dist_seg((x as f64 + 0.5, y as f64 + 0.5), a, b);
            let cov = r + 0.5 - d;
            if cov > 0.0 {
                c.blend(x, y, col, cov);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bresenham_draws_axis_lines_and_diagonals_exactly() {
        assert_eq!(bresenham(0, 0, 3, 0), [(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert_eq!(bresenham(2, 2, -1, -1), [(2, 2), (1, 1), (0, 0), (-1, -1)]);
        assert_eq!(bresenham(5, 5, 5, 5), [(5, 5)]);
    }

    #[test]
    fn the_distance_to_a_segment_is_measured_to_its_ends_past_them() {
        let (a, b) = ((0.0, 0.0), (10.0, 0.0));
        assert_eq!(dist_seg((5.0, 3.0), a, b), 3.0);
        assert_eq!(
            dist_seg((13.0, 4.0), a, b),
            5.0,
            "past the end: distance to b"
        );
    }

    #[test]
    fn a_thick_line_has_round_caps() {
        let mut c = Canvas::new(20, 20, [0.0; 3]);
        thick_line(&mut c, (5.0, 10.0), (15.0, 10.0), 2.0, [1.0; 3]);
        // the edge is anti-aliased, so look at coverage: more than half, or less than half
        assert!(c.get(3, 10)[0] > 0.5, "the cap reaches r past the end");
        assert!(
            c.get(3, 8)[0] < 0.5,
            "but not the corner a square cap would fill"
        );
    }
}
