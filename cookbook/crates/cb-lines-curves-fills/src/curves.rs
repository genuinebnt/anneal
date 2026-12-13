//! Curves: de Casteljau evaluation and splitting, adaptive flattening to a tolerance, quadratic to cubic, and
//! Catmull-Rom splines written as cubic Bezier segments.

use crate::canvas::Pt;

fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}
/// de Casteljau for a cubic: returns the point AND the two sub-curves split at t.
pub(crate) fn decasteljau(c: [Pt; 4], t: f64) -> (Pt, [Pt; 4], [Pt; 4]) {
    let (a, b, d) = (
        lerp(c[0], c[1], t),
        lerp(c[1], c[2], t),
        lerp(c[2], c[3], t),
    );
    let (e, f) = (lerp(a, b, t), lerp(b, d, t));
    let p = lerp(e, f, t);
    (p, [c[0], a, e, p], [p, f, d, c[3]])
}
pub(crate) fn quad_to_cubic(q: [Pt; 3]) -> [Pt; 4] {
    [
        q[0],
        lerp(q[0], q[1], 2.0 / 3.0),
        lerp(q[2], q[1], 2.0 / 3.0),
        q[2],
    ]
}
fn dist_line(p: Pt, a: Pt, b: Pt) -> f64 {
    let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    if l < 1e-12 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)).abs() / l
}
/// Adaptive flattening: split until both inner control points are within `tol` of the chord.
fn flatten(c: [Pt; 4], tol: f64, out: &mut Vec<Pt>, depth: u32) {
    if depth >= 16 || (dist_line(c[1], c[0], c[3]) <= tol && dist_line(c[2], c[0], c[3]) <= tol) {
        out.push(c[3]);
    } else {
        let (_, l, r) = decasteljau(c, 0.5);
        flatten(l, tol, out, depth + 1);
        flatten(r, tol, out, depth + 1);
    }
}
pub(crate) fn flatten_curve(c: [Pt; 4], tol: f64) -> Vec<Pt> {
    let mut v = vec![c[0]];
    flatten(c, tol, &mut v, 0);
    v
}
/// Uniform Catmull-Rom through pts (endpoints duplicated), as one cubic Bezier per span.
pub(crate) fn catmull_rom(pts: &[Pt]) -> Vec<[Pt; 4]> {
    let mut v = vec![pts[0]];
    v.extend_from_slice(pts);
    v.push(*pts.last().unwrap());
    (1..v.len() - 2)
        .map(|i| {
            let (p0, p1, p2, p3) = (v[i - 1], v[i], v[i + 1], v[i + 2]);
            [
                p1,
                (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0),
                (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0),
                p2,
            ]
        })
        .collect()
}
pub(crate) fn cubic_deriv(c: [Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let (d0, d1, d2) = (
        (c[1].0 - c[0].0, c[1].1 - c[0].1),
        (c[2].0 - c[1].0, c[2].1 - c[1].1),
        (c[3].0 - c[2].0, c[3].1 - c[2].1),
    );
    (
        3.0 * (u * u * d0.0 + 2.0 * u * t * d1.0 + t * t * d2.0),
        3.0 * (u * u * d0.1 + 2.0 * u * t * d1.1 + t * t * d2.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cubic_starts_and_ends_on_its_end_points() {
        let c = [(0.0, 0.0), (1.0, 3.0), (4.0, 3.0), (5.0, 0.0)];
        assert_eq!(decasteljau(c, 0.0).0, c[0]);
        assert_eq!(decasteljau(c, 1.0).0, c[3]);
        let flat = flatten_curve(c, 0.1);
        assert_eq!((flat[0], *flat.last().unwrap()), (c[0], c[3]));
    }

    #[test]
    fn a_straight_cubic_needs_one_segment() {
        let c = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
        assert_eq!(flatten_curve(c, 0.01).len(), 2);
    }

    #[test]
    fn a_quadratic_raised_to_a_cubic_traces_the_same_curve() {
        let q = [(0.0, 0.0), (2.0, 4.0), (4.0, 0.0)];
        let mid = decasteljau(quad_to_cubic(q), 0.5).0;
        // the quadratic at t = 1/2 is (q0 + 2 q1 + q2) / 4
        assert!(
            (mid.0 - 2.0).abs() < 1e-12 && (mid.1 - 2.0).abs() < 1e-12,
            "{mid:?}"
        );
    }
}
