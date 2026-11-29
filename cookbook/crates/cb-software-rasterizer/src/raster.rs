//! The exact integer core. Vertices are snapped to 1/256 pixel, so edge functions are exact in i64: a pixel centre
//! is inside when all three are >= 0, a centre exactly on an edge is drawn only for a top or left edge, and the edge
//! functions divided by the area are the barycentric weights. Bresenham draws the wireframe.

pub(crate) const SUB: i64 = 256; // sub-pixel precision: coordinates are integers in 1/256 pixel
pub(crate) type P = (i64, i64);

pub(crate) fn snap(x: f32) -> i64 {
    (x as f64 * SUB as f64).round() as i64
}
/// Edge function: twice the signed area of (a, b, p). Exact in i64.
pub(crate) fn edge(a: P, b: P, p: P) -> i64 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}
/// With our sign convention (inside means all edge functions >= 0), top edges are horizontal going +x
/// and left edges go up the screen (dy < 0).
fn top_left(a: P, b: P) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    dy < 0 || (dy == 0 && dx > 0)
}
pub(crate) fn area2(v: [P; 3]) -> i64 {
    edge(v[0], v[1], v[2])
}

/// Calls `f(x, y, [e0,e1,e2], area)` for each covered pixel. Requires area > 0 (orient the triangle first).
/// e_i is the edge function opposite vertex i, so weight_i = e_i / area.
pub(crate) fn raster(v: [P; 3], w: i32, h: i32, mut f: impl FnMut(i32, i32, [i64; 3], i64)) {
    let area = area2(v);
    assert!(area > 0, "raster needs positively oriented triangles");
    let tl = [
        top_left(v[1], v[2]),
        top_left(v[2], v[0]),
        top_left(v[0], v[1]),
    ];
    let minx = (v.iter().map(|p| p.0).min().unwrap().div_euclid(SUB) as i32).max(0);
    let maxx = (v.iter().map(|p| p.0).max().unwrap().div_euclid(SUB) as i32).min(w - 1);
    let miny = (v.iter().map(|p| p.1).min().unwrap().div_euclid(SUB) as i32).max(0);
    let maxy = (v.iter().map(|p| p.1).max().unwrap().div_euclid(SUB) as i32).min(h - 1);
    for y in miny..=maxy {
        for x in minx..=maxx {
            let p = (x as i64 * SUB + SUB / 2, y as i64 * SUB + SUB / 2); // pixel centre
            let e = [
                edge(v[1], v[2], p),
                edge(v[2], v[0], p),
                edge(v[0], v[1], p),
            ];
            if (0..3).all(|i| e[i] > 0 || (e[i] == 0 && tl[i])) {
                f(x, y, e, area);
            }
        }
    }
}

/// Coverage counts (how many of the given triangles cover each pixel).
pub(crate) fn coverage(tris: &[[P; 3]], w: i32, h: i32) -> Vec<u8> {
    let mut c = vec![0u8; (w * h) as usize];
    for t in tris {
        let mut t = *t;
        let a = area2(t);
        if a == 0 {
            continue;
        }
        if a < 0 {
            t.swap(1, 2);
        }
        raster(t, w, h, |x, y, _, _| c[(y * w + x) as usize] += 1);
    }
    c
}

/// Bresenham: integer-only line, all octants.
pub(crate) fn bresenham(
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    mut plot: impl FnMut(i32, i32),
) {
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    loop {
        plot(x0, y0);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_aligned_square_covers_its_pixels_exactly_once() {
        let p = |x: i64, y: i64| (x * SUB, y * SUB);
        let (a, b, c, d) = (p(1, 1), p(5, 1), p(5, 4), p(1, 4));
        let cov = coverage(&[[a, b, c], [a, c, d]], 8, 8);
        assert_eq!(cov.iter().filter(|&&n| n == 1).count(), 12);
        assert!(cov.iter().all(|&n| n <= 1));
    }

    #[test]
    fn top_and_left_edges_are_the_ones_with_the_documented_directions() {
        assert!(top_left((0, 0), (10, 0)), "horizontal, going +x: top");
        assert!(!top_left((10, 0), (0, 0)), "horizontal, going -x: bottom");
        assert!(top_left((0, 10), (0, 0)), "going up the screen: left");
        assert!(!top_left((0, 0), (0, 10)), "going down: right");
    }

    #[test]
    fn snapping_rounds_to_the_nearest_sub_pixel() {
        assert_eq!(snap(1.0), SUB);
        assert_eq!(snap(0.5 / SUB as f32), 1);
        assert_eq!(snap(-0.25), -SUB / 4);
    }
}
