//! Fractals two ways. Escape-time fractals (Mandelbrot, Julia) iterate z -> z^2 + c with smooth colouring. L-systems
//! rewrite a string in parallel, and a turtle turns it into line segments that `fit` scales onto a canvas.

// ---------- Mandelbrot / Julia ----------
const BAILOUT2: f64 = 65536.0; // large bailout makes the smooth formula accurate
/// Returns (iteration count, smooth value). Interior points return (max_iter, max_iter).
fn escape(mut x: f64, mut y: f64, cx: f64, cy: f64, max_iter: u32) -> (u32, f64) {
    for n in 0..max_iter {
        let (x2, y2) = (x * x, y * y);
        if x2 + y2 > BAILOUT2 {
            let mu = n as f64 + 1.0 - (0.5 * (x2 + y2).ln()).ln() / std::f64::consts::LN_2;
            return (n, mu);
        }
        y = 2.0 * x * y + cy;
        x = x2 - y2 + cx;
    }
    (max_iter, max_iter as f64)
}
pub(crate) fn in_cardioid_or_bulb(x: f64, y: f64) -> bool {
    let q = (x - 0.25) * (x - 0.25) + y * y;
    q * (q + (x - 0.25)) < 0.25 * y * y || (x + 1.0) * (x + 1.0) + y * y < 0.0625
}
pub(crate) fn mandelbrot(cx: f64, cy: f64, max_iter: u32, shortcut: bool) -> (u32, f64) {
    if shortcut && in_cardioid_or_bulb(cx, cy) {
        return (max_iter, max_iter as f64);
    }
    escape(0.0, 0.0, cx, cy, max_iter)
}
pub(crate) fn julia(x: f64, y: f64, c: (f64, f64), max_iter: u32) -> (u32, f64) {
    escape(x, y, c.0, c.1, max_iter)
}

// ---------- L-systems ----------
pub(crate) fn expand(axiom: &str, rules: &[(char, &str)], n: u32) -> String {
    let mut s = axiom.to_string();
    for _ in 0..n {
        s = s
            .chars()
            .map(|c| {
                rules
                    .iter()
                    .find(|r| r.0 == c)
                    .map_or(c.to_string(), |r| r.1.to_string())
            })
            .collect();
    }
    s
}
pub(crate) type Seg = (f64, f64, f64, f64);
/// Turtle interpretation: F/G forward (F draws), +/- turn, [ ] push/pop. Heading 0 = up. Returns segments and end position.
pub(crate) fn turtle(s: &str, angle_deg: f64) -> (Vec<Seg>, (f64, f64)) {
    let (mut x, mut y, mut a) = (0.0f64, 0.0f64, 90.0f64);
    let (mut stack, mut segs) = (vec![], vec![]);
    for c in s.chars() {
        match c {
            'F' | 'G' => {
                let (nx, ny) = (x + a.to_radians().cos(), y + a.to_radians().sin());
                if c == 'F' {
                    segs.push((x, y, nx, ny));
                }
                x = nx;
                y = ny;
            }
            '+' => a += angle_deg,
            '-' => a -= angle_deg,
            '[' => stack.push((x, y, a)),
            ']' => {
                let t = stack.pop().expect("balanced brackets");
                x = t.0;
                y = t.1;
                a = t.2;
            }
            _ => {}
        }
    }
    (segs, (x, y))
}
/// Bounding-box auto-fit: uniform scale + centring into w x h (y flipped to screen coordinates).
pub(crate) fn fit(segs: &[Seg], w: i32, h: i32, margin: f64) -> Vec<(i32, i32, i32, i32)> {
    let xs = segs.iter().flat_map(|s| [s.0, s.2]);
    let ys = segs.iter().flat_map(|s| [s.1, s.3]);
    let (x0, x1) = (
        xs.clone().fold(f64::MAX, f64::min),
        xs.fold(f64::MIN, f64::max),
    );
    let (y0, y1) = (
        ys.clone().fold(f64::MAX, f64::min),
        ys.fold(f64::MIN, f64::max),
    );
    let sc = ((w as f64 - 2.0 * margin) / (x1 - x0).max(1e-9))
        .min((h as f64 - 2.0 * margin) / (y1 - y0).max(1e-9));
    let (ox, oy) = (
        (w as f64 - (x1 - x0) * sc) / 2.0,
        (h as f64 - (y1 - y0) * sc) / 2.0,
    );
    let map = |x: f64, y: f64| {
        (
            ((x - x0) * sc + ox).round() as i32,
            (h as f64 - ((y - y0) * sc + oy)).round() as i32,
        )
    };
    segs.iter()
        .map(|s| {
            let (a, b) = (map(s.0, s.1), map(s.2, s.3));
            (a.0, a.1, b.0, b.1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_centre_and_minus_one_never_escape() {
        assert_eq!(mandelbrot(0.0, 0.0, 500, false).0, 500);
        assert_eq!(
            mandelbrot(-1.0, 0.0, 500, false).0,
            500,
            "the period-2 bulb"
        );
        assert!(in_cardioid_or_bulb(0.0, 0.0) && in_cardioid_or_bulb(-1.0, 0.0));
        assert!(
            mandelbrot(1.0, 1.0, 500, false).0 < 10,
            "far outside escapes fast"
        );
    }

    #[test]
    fn a_square_turtle_walk_comes_home() {
        let (segs, end) = turtle("F+F+F+F", 90.0);
        assert_eq!(segs.len(), 4);
        assert!(end.0.abs() < 1e-9 && end.1.abs() < 1e-9);
    }

    #[test]
    fn expand_leaves_symbols_without_a_rule() {
        assert_eq!(expand("A+B", &[('A', "AB")], 2), "ABB+B");
    }
}
