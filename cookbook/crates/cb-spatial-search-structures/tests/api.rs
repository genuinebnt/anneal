//! The public API, used the way a reader would use it: build an index over some points, words or rectangles, ask it
//! what is near, and compare with a scan.

use spatial_search_structures::{
    BkTree, Grid, KdTree, Q_CAP, Quadtree, RTree, Rect, Rng, VpTree, dist2, levenshtein,
};

#[test]
fn a_kd_tree_over_3d_points() {
    let pts = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.4, 0.5, 0.6, 0.9, 0.1, 0.0];
    let tree = KdTree::build(&pts, 3);
    let (d, i, _) = tree.nearest(&[0.5, 0.5, 0.5]);
    assert_eq!(i, 2);
    assert!((d - dist2(&pts[6..9], &[0.5, 0.5, 0.5])).abs() < 1e-15);
    let (two, _) = tree.knn(&[1.0, 0.0, 0.0], 2);
    assert_eq!(two.iter().map(|p| p.1).collect::<Vec<_>>(), [3, 2]); // (0.4, 0.5, 0.6) is just closer than the origin
}

#[test]
fn a_quadtree_answers_range_and_nearest_queries() {
    let pts: Vec<(f64, f64)> = (0..10 * Q_CAP)
        .map(|i| ((i % 10) as f64 / 10.0, (i / 10) as f64 / 80.0))
        .collect();
    let qt = Quadtree::new(&pts);
    let (got, _) = qt.range(0.0, 0.0, 0.05, 1.0);
    assert_eq!(got.len(), Q_CAP);
    let (d, _, _) = qt.nearest((0.51, 0.0));
    assert!((d - 0.0001).abs() < 1e-12);
}

#[test]
fn an_r_tree_window_query_matches_a_scan() {
    let rects: Vec<Rect> = (0..1000)
        .map(|i| {
            let (x, y) = ((i % 37) as f64, (i / 37) as f64);
            Rect::new(x, y, x + 0.5, y + 0.5)
        })
        .collect();
    let rt = RTree::bulk_load(rects.clone(), 8);
    for k in 0..20 {
        let w = Rect::new(k as f64, 3.0, k as f64 + 2.0, 5.0 + (k % 3) as f64);
        let (mut got, _) = rt.window(&w);
        got.sort();
        let want: Vec<usize> = (0..rects.len())
            .filter(|&i| rects[i].intersects(&w))
            .collect();
        assert_eq!(got, want);
    }
}

#[test]
fn a_grid_finds_neighbours_within_its_cell_size() {
    let pts = [(0.0, 0.0), (0.05, 0.0), (0.2, 0.0)];
    let mut got = Grid::new(&pts, 0.1).within((0.0, 0.0), 0.1);
    got.sort();
    assert_eq!(got, vec![0, 1]);
}

#[test]
fn a_bk_tree_suggests_spellings() {
    let mut bk = BkTree::new();
    for w in ["hello", "help", "shell", "yellow", "world"] {
        bk.insert(w);
    }
    let (mut got, _) = bk.query("helo", 1);
    got.sort();
    assert_eq!(got, ["hello", "help"]);
    assert_eq!(levenshtein(b"helo", b"yellow"), 3);
}

#[test]
fn a_vp_tree_needs_only_a_metric() {
    let words = ["apple", "apply", "ample", "maple", "angle", "eagle"];
    let ed = |a: usize, b: usize| levenshtein(words[a].as_bytes(), words[b].as_bytes()) as f64;
    let vp = VpTree::build((0..words.len()).collect(), &ed, &mut Rng::new(3));
    let (got, _) = vp.knn(&|i| levenshtein(b"appel", words[i].as_bytes()) as f64, 2);
    // "apple" and "apply" are both two edits away; nothing is closer
    assert_eq!((got[0].0, got[1].0), (2.0, 2.0));
    let mut two: Vec<usize> = got.iter().map(|g| g.1).collect();
    two.sort();
    assert_eq!(two, [0, 1]);
}
