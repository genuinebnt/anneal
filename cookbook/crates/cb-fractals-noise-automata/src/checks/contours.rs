//! Marching squares: every sign-changing grid edge is used, each by exactly two segments, so every contour closes.

use crate::contours::{Edge, edge_point, marching_squares};
use crate::noise::Noise;

pub(crate) fn contour_field(n: &Noise, w: usize, h: usize) -> Vec<f64> {
    let mut f = vec![0.0; w * h];
    for j in 0..h {
        for i in 0..w {
            f[j * w + i] = if i == 0 || j == 0 || i == w - 1 || j == h - 1 {
                -1.0
            } else {
                n.fbm(i as f64 * 0.17, j as f64 * 0.17, 3)
            };
        }
    }
    f
}
pub(crate) fn test_marching(n: &Noise) {
    let (w, h) = (34, 26);
    let f = contour_field(n, w, h);
    for iso in [-0.1, 0.0, 0.15] {
        let c = marching_squares(&f, w, h, iso);
        let mut deg = std::collections::HashMap::new();
        for (a, b) in &c.segs {
            *deg.entry(*a).or_insert(0) += 1;
            *deg.entry(*b).or_insert(0) += 1;
        }
        // independent count of sign-changing grid edges
        let mut crossing = 0;
        for j in 0..h {
            for i in 0..w {
                for (di, dj) in [(1, 0), (0, 1)] {
                    if i + di < w
                        && j + dj < h
                        && (f[j * w + i] >= iso) != (f[(j + dj) * w + i + di] >= iso)
                    {
                        crossing += 1;
                    }
                }
            }
        }
        assert_eq!(
            deg.len(),
            crossing,
            "every crossing edge is used, and only those"
        );
        assert!(
            deg.values().all(|&d| d == 2),
            "each crossing edge is shared by exactly two segments: contours are closed"
        );
        for e in deg.keys() {
            let p = edge_point(*e, &f, w, iso);
            assert!(p.0 >= 0.0 && p.1 >= 0.0 && p.0 <= (w - 1) as f64 && p.1 <= (h - 1) as f64);
        }
        // count closed loops by union-find over segments
        let mut parent: std::collections::HashMap<Edge, Edge> =
            deg.keys().map(|&e| (e, e)).collect();
        fn find(p: &mut std::collections::HashMap<Edge, Edge>, e: Edge) -> Edge {
            let q = p[&e];
            if q == e {
                e
            } else {
                let r = find(p, q);
                p.insert(e, r);
                r
            }
        }
        for (a, b) in &c.segs {
            let (ra, rb) = (find(&mut parent, *a), find(&mut parent, *b));
            parent.insert(ra, rb);
        }
        let keys: Vec<Edge> = parent.keys().cloned().collect();
        let loops = keys
            .iter()
            .map(|&e| find(&mut parent, e))
            .collect::<std::collections::HashSet<_>>()
            .len();
        println!(
            "marching squares iso={iso:>5}: {} segments, {} crossing edges all degree 2, {} closed loops",
            c.segs.len(),
            crossing,
            loops
        );
    }
}
