//! Marching squares: classify each cell's corners against the level, then join the interpolated crossings on its
//! edges. Every crossing edge is shared by two cells, so the contours close.

pub(crate) type Edge = (bool, usize, usize); // (horizontal?, i, j): horizontal edge joins vertex (i,j)-(i+1,j); vertical (i,j)-(i,j+1)
pub(crate) struct Contours {
    pub(crate) segs: Vec<(Edge, Edge)>,
}
pub(crate) fn marching_squares(f: &[f64], w: usize, h: usize, iso: f64) -> Contours {
    let at = |i: usize, j: usize| f[j * w + i];
    let mut segs = vec![];
    for j in 0..h - 1 {
        for i in 0..w - 1 {
            let inside = |v: f64| (v >= iso) as usize;
            let idx = inside(at(i, j))
                | inside(at(i + 1, j)) << 1
                | inside(at(i + 1, j + 1)) << 2
                | inside(at(i, j + 1)) << 3;
            let (t, b, l, r): (Edge, Edge, Edge, Edge) = (
                (true, i, j),
                (true, i, j + 1),
                (false, i, j),
                (false, i + 1, j),
            );
            let centre = (at(i, j) + at(i + 1, j) + at(i + 1, j + 1) + at(i, j + 1)) / 4.0 >= iso;
            match idx {
                0 | 15 => {}
                1 | 14 => segs.push((l, t)),
                2 | 13 => segs.push((t, r)),
                3 | 12 => segs.push((l, r)),
                4 | 11 => segs.push((r, b)),
                6 | 9 => segs.push((t, b)),
                7 | 8 => segs.push((b, l)),
                5 | 10 => {
                    // saddle: the centre value decides whether the inside corners are joined
                    let join_inside = centre;
                    let a_in = idx == 5; // corners a,c inside when 5; b,d inside when 10
                    if join_inside == a_in {
                        segs.extend([(t, r), (b, l)]);
                    } else {
                        segs.extend([(l, t), (r, b)]);
                    }
                }
                _ => unreachable!(),
            }
        }
    }
    Contours { segs }
}
pub(crate) fn edge_point(e: Edge, f: &[f64], w: usize, iso: f64) -> (f64, f64) {
    let (a, b) = if e.0 {
        ((e.1, e.2), (e.1 + 1, e.2))
    } else {
        ((e.1, e.2), (e.1, e.2 + 1))
    };
    let (fa, fb) = (f[a.1 * w + a.0], f[b.1 * w + b.0]);
    let t = (iso - fa) / (fb - fa);
    (
        a.0 as f64 + (b.0 - a.0) as f64 * t,
        a.1 as f64 + (b.1 - a.1) as f64 * t,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bump_makes_one_closed_diamond() {
        // a 3x3 field, only the centre above the level: four segments around it
        let f = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let c = marching_squares(&f, 3, 3, 0.5);
        assert_eq!(c.segs.len(), 4);
        for (a, b) in &c.segs {
            for e in [a, b] {
                let p = edge_point(*e, &f, 3, 0.5);
                assert!(
                    ((p.0 - 1.0).abs() - 0.5).abs() < 1e-12
                        || ((p.1 - 1.0).abs() - 0.5).abs() < 1e-12
                );
            }
        }
    }

    #[test]
    fn a_flat_field_has_no_contour() {
        assert!(marching_squares(&[0.2; 16], 4, 4, 0.5).segs.is_empty());
    }
}
