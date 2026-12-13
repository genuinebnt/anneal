//! Filling regions: flood fill with an explicit stack (4- or 8-connected), scanline polygon fill by the even-odd or
//! non-zero rule (with a ray-casting oracle), and signed distance fields, negative inside.

use crate::canvas::{Canvas, Pt, Rgb};
use crate::lines::dist_seg;

/// Iterative flood fill with an explicit stack. Returns the number of pixels changed.
pub(crate) fn flood_fill(c: &mut Canvas, sx: i32, sy: i32, fill: Rgb, eight: bool) -> usize {
    if !c.inb(sx, sy) {
        return 0;
    }
    let target = c.get(sx, sy);
    if target == fill {
        return 0;
    }
    let dirs: &[(i32, i32)] = if eight {
        &[
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ]
    } else {
        &[(1, 0), (-1, 0), (0, 1), (0, -1)]
    };
    let (mut stack, mut n) = (vec![(sx, sy)], 0);
    while let Some((x, y)) = stack.pop() {
        if !c.inb(x, y) || c.get(x, y) != target {
            continue;
        }
        c.put(x, y, fill);
        n += 1;
        for (dx, dy) in dirs {
            stack.push((x + dx, y + dy));
        }
    }
    n
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Rule {
    EvenOdd,
    NonZero,
}
/// Scanline fill; calls span(y, x_first, x_last) (inclusive) for pixels whose CENTRE (x+0.5, y+0.5) is inside.
pub(crate) fn fill_polygon(poly: &[Pt], rule: Rule, mut span: impl FnMut(i32, i32, i32)) {
    let ymin = poly.iter().map(|p| p.1).fold(f64::MAX, f64::min).floor() as i32;
    let ymax = poly.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil() as i32;
    for y in ymin..=ymax {
        let yc = y as f64 + 0.5;
        let mut xs: Vec<(f64, i32)> = vec![];
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let dir = if a.1 <= yc && b.1 > yc {
                1
            } else if b.1 <= yc && a.1 > yc {
                -1
            } else {
                continue;
            };
            xs.push((a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0), dir));
        }
        xs.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap());
        let (mut wn, mut start) = (0i32, 0.0);
        let inside = |w: i32| {
            if rule == Rule::EvenOdd {
                w & 1 != 0
            } else {
                w != 0
            }
        };
        for (x, d) in xs {
            let was = inside(wn);
            wn += d;
            let now = inside(wn);
            if !was && now {
                start = x;
            }
            if was && !now {
                let (x0, x1) = ((start - 0.5).ceil() as i32, (x - 0.5).ceil() as i32 - 1);
                if x1 >= x0 {
                    span(y, x0, x1);
                }
            }
        }
    }
}
/// Independent oracles: classic ray casting (even-odd) and Sunday's winding number (non-zero).
pub(crate) fn oracle(poly: &[Pt], p: Pt, rule: Rule) -> bool {
    let (mut odd, mut wn) = (false, 0);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            odd = !odd;
        }
        let left = (b.0 - a.0) * (p.1 - a.1) - (p.0 - a.0) * (b.1 - a.1);
        if a.1 <= p.1 && b.1 > p.1 && left > 0.0 {
            wn += 1;
        }
        if a.1 > p.1 && b.1 <= p.1 && left < 0.0 {
            wn -= 1;
        }
    }
    if rule == Rule::EvenOdd { odd } else { wn != 0 }
}

// ---------- signed distance functions ----------
pub(crate) fn sd_circle(p: Pt, c: Pt, r: f64) -> f64 {
    ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt() - r
}
pub(crate) fn sd_box(p: Pt, c: Pt, half: Pt) -> f64 {
    let (dx, dy) = ((p.0 - c.0).abs() - half.0, (p.1 - c.1).abs() - half.1);
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0)
}
pub(crate) fn sd_segment(p: Pt, a: Pt, b: Pt, r: f64) -> f64 {
    dist_seg(p, a, b) - r
}
/// Polynomial smooth minimum: <= min(a,b), and within k/4 of it.
pub(crate) fn smin(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_fills_its_area_once() {
        let sq = [(2.0, 2.0), (12.0, 2.0), (12.0, 12.0), (2.0, 12.0)];
        let mut n = 0;
        fill_polygon(&sq, Rule::EvenOdd, |_, x0, x1| n += x1 - x0 + 1);
        assert_eq!(n, 100);
    }

    #[test]
    fn the_two_rules_disagree_on_an_overlap_drawn_twice() {
        // the same square twice, same direction: winding 2 inside
        let sq = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        let twice: Vec<Pt> = sq.iter().chain(sq.iter()).copied().collect();
        assert!(oracle(&twice, (2.0, 2.0), Rule::NonZero));
        assert!(!oracle(&twice, (2.0, 2.0), Rule::EvenOdd));
    }

    #[test]
    fn flood_fill_stops_at_a_border_and_counts_pixels() {
        let mut c = Canvas::new(5, 5, [0.0; 3]);
        for i in 0..5 {
            c.put(2, i, [1.0; 3]);
        }
        assert_eq!(flood_fill(&mut c, 0, 0, [0.5; 3], false), 10);
    }

    #[test]
    fn distance_fields_are_negative_inside_and_zero_on_the_edge() {
        assert_eq!(sd_circle((3.0, 4.0), (0.0, 0.0), 5.0), 0.0);
        assert!(sd_box((0.0, 0.0), (0.0, 0.0), (1.0, 1.0)) < 0.0);
        assert!(smin(1.0, 1.0, 0.5) < 1.0, "smooth min dips below both");
    }
}
