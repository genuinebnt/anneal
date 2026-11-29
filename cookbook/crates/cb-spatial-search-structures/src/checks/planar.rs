//! Sections 2 to 4: the quadtree on clustered points, the STR R-tree on small rectangles, and the grid hash, each
//! against a linear scan.

use crate::grid::Grid;
use crate::quadtree::Quadtree;
use crate::rng::Rng;
use crate::rtree::{RTree, Rect};

pub fn quadtree(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();

    // ---- 2. quadtree
    let pts2: Vec<(f64, f64)> = (0..50_000)
        .map(|i| {
            if i % 5 == 0 {
                (rng.unit() * 0.1 + 0.4, rng.unit() * 0.1 + 0.4)
            } else {
                (rng.unit(), rng.unit())
            }
        }) // a dense hot spot
        .collect();
    let qt = Quadtree::new(&pts2);
    let (mut vr, mut vn) = (0, 0);
    for _ in 0..200 {
        let (x, y) = (rng.unit() * 0.9, rng.unit() * 0.9);
        let (mut got, v) = qt.range(x, y, x + 0.05, y + 0.05);
        got.sort();
        let want: Vec<usize> = (0..pts2.len())
            .filter(|&i| {
                pts2[i].0 >= x && pts2[i].0 <= x + 0.05 && pts2[i].1 >= y && pts2[i].1 <= y + 0.05
            })
            .collect();
        assert_eq!(got, want);
        vr += v;
        let q = (rng.unit(), rng.unit());
        let (d, _, v) = qt.nearest(q);
        let wd = pts2
            .iter()
            .map(|p| (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2))
            .fold(f64::INFINITY, f64::min);
        assert!((d - wd).abs() < 1e-15);
        vn += v;
    }
    let maxdepth = qt.nodes.iter().map(|n| n.depth).max().unwrap();
    out.push(format!(
        "== quadtree: {} points, {} nodes, max depth {maxdepth}; avg nodes visited: range {:.0}, nearest {:.0}",
        pts2.len(),
        qt.nodes.len(),
        vr as f64 / 200.0,
        vn as f64 / 200.0
    ));
    assert!(vn as f64 / 200.0 < 200.0);
    out
}

pub fn rtree(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();

    // ---- 3. STR R-tree
    let rects: Vec<Rect> = (0..40_000)
        .map(|_| {
            let (x, y) = (rng.unit(), rng.unit());
            Rect {
                x0: x,
                y0: y,
                x1: x + rng.unit() * 0.01,
                y1: y + rng.unit() * 0.01,
            }
        })
        .collect();
    let rt = RTree::bulk_load(rects.clone(), 16);
    let mut vis = 0;
    for _ in 0..300 {
        let (x, y) = (rng.unit(), rng.unit());
        let w = Rect {
            x0: x,
            y0: y,
            x1: x + 0.03,
            y1: y + 0.03,
        };
        let (mut got, v) = rt.window(&w);
        got.sort();
        let want: Vec<usize> = (0..rects.len())
            .filter(|&i| rects[i].intersects(&w))
            .collect();
        assert_eq!(got, want);
        vis += v;
    }
    out.push(format!(
        "== STR R-tree: {} rects, fan-out 16, {} nodes, height {}; window query visits {:.0} nodes (scan = {})",
        rects.len(),
        rt.nodes.len(),
        rt.height(),
        vis as f64 / 300.0,
        rects.len()
    ));
    assert!((vis as f64 / 300.0) < 400.0);
    out
}

pub fn grid(rng: &mut Rng) -> Vec<String> {
    let mut out = Vec::new();

    // ---- 4. grid
    let gp: Vec<(f64, f64)> = (0..20_000).map(|_| (rng.unit(), rng.unit())).collect();
    let r = 0.01;
    let grid = Grid::new(&gp, r);
    let mut pairs = 0usize;
    for (i, &p) in gp.iter().enumerate().take(500) {
        let mut got = grid.within(p, r);
        got.sort();
        let want: Vec<usize> = (0..gp.len())
            .filter(|&j| (gp[j].0 - p.0).powi(2) + (gp[j].1 - p.1).powi(2) <= r * r)
            .collect();
        assert_eq!(got, want);
        pairs += got.len() - 1; // minus itself
        assert!(got.contains(&i));
    }
    out.push(format!(
        "== grid hash: {} cells for {} points; 500 radius-{r} queries equal brute force ({:.1} neighbours each)",
        grid.cells.len(),
        gp.len(),
        pairs as f64 / 500.0
    ));
    out
}
