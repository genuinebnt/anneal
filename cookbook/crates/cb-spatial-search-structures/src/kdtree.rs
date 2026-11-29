//! Section 1: the k-d tree: a median split on a cycling axis, stored implicitly in one index array. Nearest neighbour
//! with branch pruning, k-nearest with a bounded max-heap, and an orthogonal range query. Each query counts the nodes
//! it visits.

use std::collections::BinaryHeap;

use crate::metrics::dist2;

pub struct KdTree<'a> {
    pts: &'a [f64],
    dim: usize,
    idx: Vec<usize>, // idx[mid] of every slice is that subtree's node
}

impl<'a> KdTree<'a> {
    pub fn build(pts: &'a [f64], dim: usize) -> Self {
        let n = pts.len() / dim;
        let mut t = KdTree {
            pts,
            dim,
            idx: (0..n).collect(),
        };
        t.split(0, n, 0);
        t
    }
    pub(crate) fn p(&self, i: usize) -> &[f64] {
        &self.pts[i * self.dim..(i + 1) * self.dim]
    }
    fn split(&mut self, lo: usize, hi: usize, depth: usize) {
        if hi - lo <= 1 {
            return;
        }
        let (axis, mid, pts, dim) = (depth % self.dim, (lo + hi) / 2, self.pts, self.dim);
        self.idx[lo..hi].select_nth_unstable_by(mid - lo, |&a, &b| {
            pts[a * dim + axis].total_cmp(&pts[b * dim + axis])
        });
        self.split(lo, mid, depth + 1);
        self.split(mid + 1, hi, depth + 1);
    }
    pub fn nearest(&self, q: &[f64]) -> (f64, usize, u64) {
        let mut best = (f64::INFINITY, usize::MAX);
        let mut visited = 0;
        self.nn(0, self.idx.len(), 0, q, &mut best, &mut visited);
        (best.0, best.1, visited)
    }
    fn nn(
        &self,
        lo: usize,
        hi: usize,
        depth: usize,
        q: &[f64],
        best: &mut (f64, usize),
        visited: &mut u64,
    ) {
        if lo >= hi {
            return;
        }
        let (axis, mid) = (depth % self.dim, (lo + hi) / 2);
        let i = self.idx[mid];
        *visited += 1;
        let d = dist2(self.p(i), q);
        if d < best.0 {
            *best = (d, i);
        }
        let diff = q[axis] - self.p(i)[axis];
        let ((nl, nh), (fl, fh)) = if diff < 0.0 {
            ((lo, mid), (mid + 1, hi))
        } else {
            ((mid + 1, hi), (lo, mid))
        };
        self.nn(nl, nh, depth + 1, q, best, visited);
        if diff * diff < best.0 {
            self.nn(fl, fh, depth + 1, q, best, visited);
        }
    }
    /// k nearest as (dist2, index), nearest first, plus nodes visited.
    pub fn knn(&self, q: &[f64], k: usize) -> (Vec<(f64, usize)>, u64) {
        let mut heap: BinaryHeap<(u64, usize)> = BinaryHeap::new(); // max-heap on dist2 bits (positive f64 sorts like u64)
        let mut visited = 0;
        if k > 0 {
            self.knn_rec(0, self.idx.len(), 0, q, k, &mut heap, &mut visited);
        }
        let mut v: Vec<(f64, usize)> = heap
            .into_iter()
            .map(|(b, i)| (f64::from_bits(b), i))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        (v, visited)
    }
    #[allow(clippy::too_many_arguments)]
    fn knn_rec(
        &self,
        lo: usize,
        hi: usize,
        depth: usize,
        q: &[f64],
        k: usize,
        heap: &mut BinaryHeap<(u64, usize)>,
        visited: &mut u64,
    ) {
        if lo >= hi {
            return;
        }
        let (axis, mid) = (depth % self.dim, (lo + hi) / 2);
        let i = self.idx[mid];
        *visited += 1;
        let d = dist2(self.p(i), q);
        if heap.len() < k {
            heap.push((d.to_bits(), i));
        } else if d < f64::from_bits(heap.peek().unwrap().0) {
            heap.pop();
            heap.push((d.to_bits(), i));
        }
        let diff = q[axis] - self.p(i)[axis];
        let ((nl, nh), (fl, fh)) = if diff < 0.0 {
            ((lo, mid), (mid + 1, hi))
        } else {
            ((mid + 1, hi), (lo, mid))
        };
        self.knn_rec(nl, nh, depth + 1, q, k, heap, visited);
        let bound = if heap.len() < k {
            f64::INFINITY
        } else {
            f64::from_bits(heap.peek().unwrap().0)
        };
        if diff * diff < bound {
            self.knn_rec(fl, fh, depth + 1, q, k, heap, visited);
        }
    }
    /// All points with lo[a] <= x[a] <= hi[a] on every axis.
    pub fn range(&self, qlo: &[f64], qhi: &[f64]) -> (Vec<usize>, u64) {
        let (mut out, mut visited) = (vec![], 0);
        self.range_rec(0, self.idx.len(), 0, qlo, qhi, &mut out, &mut visited);
        (out, visited)
    }
    #[allow(clippy::too_many_arguments)]
    fn range_rec(
        &self,
        lo: usize,
        hi: usize,
        depth: usize,
        qlo: &[f64],
        qhi: &[f64],
        out: &mut Vec<usize>,
        visited: &mut u64,
    ) {
        if lo >= hi {
            return;
        }
        let (axis, mid) = (depth % self.dim, (lo + hi) / 2);
        let i = self.idx[mid];
        *visited += 1;
        let p = self.p(i);
        if (0..self.dim).all(|a| qlo[a] <= p[a] && p[a] <= qhi[a]) {
            out.push(i);
        }
        if qlo[axis] <= p[axis] {
            self.range_rec(lo, mid, depth + 1, qlo, qhi, out, visited);
        }
        if qhi[axis] >= p[axis] {
            self.range_rec(mid + 1, hi, depth + 1, qlo, qhi, out, visited);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PTS: [f64; 10] = [0.1, 0.1, 0.9, 0.9, 0.5, 0.5, 0.2, 0.8, 0.8, 0.2];

    #[test]
    fn nearest_finds_the_closest_point_and_counts_its_work() {
        let t = KdTree::build(&PTS, 2);
        let (d, i, visited) = t.nearest(&[0.45, 0.5]);
        assert_eq!(i, 2);
        assert!((d - 0.0025).abs() < 1e-12);
        assert!((1..=5).contains(&visited));
    }

    #[test]
    fn the_box_query_includes_points_on_its_edges() {
        let t = KdTree::build(&PTS, 2);
        let (mut got, _) = t.range(&[0.2, 0.2], &[0.8, 0.8]);
        got.sort();
        assert_eq!(got, vec![2, 3, 4]);
    }

    #[test]
    fn k_larger_than_n_returns_every_point_nearest_first() {
        let (all, _) = KdTree::build(&PTS, 2).knn(&[0.0, 0.0], 50);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].1, 0);
        assert!(all.windows(2).all(|w| w[0].0 <= w[1].0));
    }
}
