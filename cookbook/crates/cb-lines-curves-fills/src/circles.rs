//! Midpoint circles and ellipses: walk one octant (or one quadrant, in two regions), pick between two candidate pixels
//! by the sign of the implicit function at their midpoint, then mirror.

pub(crate) fn circle_points(cx: i32, cy: i32, r: i32) -> Vec<(i32, i32)> {
    let mut out = vec![];
    let (mut x, mut y, mut d) = (0, r, 1 - r);
    while x <= y {
        for (px, py) in [
            (x, y),
            (y, x),
            (-x, y),
            (-y, x),
            (x, -y),
            (y, -x),
            (-x, -y),
            (-y, -x),
        ] {
            out.push((cx + px, cy + py));
        }
        if d < 0 {
            d += 2 * x + 3;
        } else {
            d += 2 * (x - y) + 5;
            y -= 1;
        }
        x += 1;
    }
    out
}
pub(crate) fn ellipse_points(cx: i32, cy: i32, a: i32, b: i32) -> Vec<(i32, i32)> {
    let (a2, b2) = ((a * a) as f64, (b * b) as f64);
    let (mut x, mut y) = (0i32, b);
    let mut out = vec![];
    let quad = |x: i32, y: i32, out: &mut Vec<(i32, i32)>| {
        for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
            out.push((cx + sx * x, cy + sy * y));
        }
    };
    let mut d1 = b2 - a2 * b as f64 + a2 / 4.0;
    while b2 * (x as f64) < a2 * (y as f64) {
        // region 1: slope magnitude < 1, step in x
        quad(x, y, &mut out);
        if d1 < 0.0 {
            d1 += b2 * (2 * x + 3) as f64;
        } else {
            d1 += b2 * (2 * x + 3) as f64 + a2 * (-2 * y + 2) as f64;
            y -= 1;
        }
        x += 1;
    }
    let mut d2 = b2 * (x as f64 + 0.5).powi(2) + a2 * ((y - 1) as f64).powi(2) - a2 * b2;
    while y >= 0 {
        // region 2: step in y
        quad(x, y, &mut out);
        if d2 > 0.0 {
            d2 += a2 * (-2 * y + 3) as f64;
        } else {
            d2 += b2 * (2 * x + 2) as f64 + a2 * (-2 * y + 3) as f64;
            x += 1;
        }
        y -= 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_is_symmetric_and_touches_its_four_extremes() {
        let pts = circle_points(0, 0, 10);
        for p in [(10, 0), (-10, 0), (0, 10), (0, -10)] {
            assert!(pts.contains(&p), "{p:?}");
        }
        assert!(
            pts.iter().all(|&(x, y)| pts.contains(&(y, -x))),
            "quarter-turn symmetry"
        );
    }

    #[test]
    fn an_ellipse_with_equal_axes_has_the_circles_extremes() {
        let pts = ellipse_points(0, 0, 7, 7);
        for p in [(7, 0), (-7, 0), (0, 7), (0, -7)] {
            assert!(pts.contains(&p), "{p:?}");
        }
    }
}
