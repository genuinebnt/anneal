//! Section 2: the region quadtree for points in the unit square: a leaf splits into four equal quadrants once it holds
//! more than `Q_CAP` points. Range and nearest queries skip a node by its box.

pub(crate) struct QNode {
    x: f64,
    y: f64,
    s: f64,
    kids: [usize; 4], // 0 = none (the root is never a child)
    pts: Vec<usize>,
    pub(crate) depth: u32,
}

pub struct Quadtree<'a> {
    pts: &'a [(f64, f64)],
    pub(crate) nodes: Vec<QNode>,
}

pub const Q_CAP: usize = 8;
pub(crate) const Q_MAX_DEPTH: u32 = 24;
impl<'a> Quadtree<'a> {
    /// Every point must lie in the unit square: queries skip a node by its box, so a point outside the root's box would
    /// silently be missing from their answers.
    pub fn new(pts: &'a [(f64, f64)]) -> Self {
        let unit = 0.0..=1.0;
        assert!(
            pts.iter()
                .all(|p| unit.contains(&p.0) && unit.contains(&p.1)),
            "a point outside the unit square"
        );
        let mut t = Quadtree {
            pts,
            nodes: vec![QNode {
                x: 0.0,
                y: 0.0,
                s: 1.0,
                kids: [0; 4],
                pts: vec![],
                depth: 0,
            }],
        };
        for i in 0..pts.len() {
            t.insert(i);
        }
        t
    }
    fn quadrant(n: &QNode, p: (f64, f64)) -> usize {
        let h = n.s / 2.0;
        (p.0 >= n.x + h) as usize + 2 * (p.1 >= n.y + h) as usize
    }
    fn insert(&mut self, id: usize) {
        let p = self.pts[id];
        let mut cur = 0;
        loop {
            if self.nodes[cur].kids[0] != 0 {
                cur = self.nodes[cur].kids[Self::quadrant(&self.nodes[cur], p)];
                continue;
            }
            self.nodes[cur].pts.push(id);
            if self.nodes[cur].pts.len() > Q_CAP && self.nodes[cur].depth < Q_MAX_DEPTH {
                let (x, y, h, d) = (
                    self.nodes[cur].x,
                    self.nodes[cur].y,
                    self.nodes[cur].s / 2.0,
                    self.nodes[cur].depth,
                );
                for q in 0..4 {
                    let (cx, cy) = (x + h * (q % 2) as f64, y + h * (q / 2) as f64);
                    self.nodes.push(QNode {
                        x: cx,
                        y: cy,
                        s: h,
                        kids: [0; 4],
                        pts: vec![],
                        depth: d + 1,
                    });
                    let nid = self.nodes.len() - 1;
                    self.nodes[cur].kids[q] = nid;
                }
                for moved in std::mem::take(&mut self.nodes[cur].pts) {
                    let q = Self::quadrant(&self.nodes[cur], self.pts[moved]);
                    let kid = self.nodes[cur].kids[q];
                    self.nodes[kid].pts.push(moved);
                }
            }
            return;
        }
    }
    pub fn range(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> (Vec<usize>, u64) {
        let (mut out, mut visited, mut stack) = (vec![], 0, vec![0usize]);
        while let Some(c) = stack.pop() {
            let n = &self.nodes[c];
            if n.x > x1 || n.x + n.s < x0 || n.y > y1 || n.y + n.s < y0 {
                continue;
            }
            visited += 1;
            for &i in &n.pts {
                let p = self.pts[i];
                if p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1 {
                    out.push(i);
                }
            }
            if n.kids[0] != 0 {
                stack.extend(n.kids);
            }
        }
        (out, visited)
    }
    fn box_dist2(n: &QNode, q: (f64, f64)) -> f64 {
        let dx = (n.x - q.0).max(0.0).max(q.0 - (n.x + n.s));
        let dy = (n.y - q.1).max(0.0).max(q.1 - (n.y + n.s));
        dx * dx + dy * dy
    }
    pub fn nearest(&self, q: (f64, f64)) -> (f64, usize, u64) {
        let mut best = (f64::INFINITY, usize::MAX);
        let mut visited = 0;
        self.nn(0, q, &mut best, &mut visited);
        (best.0, best.1, visited)
    }
    fn nn(&self, c: usize, q: (f64, f64), best: &mut (f64, usize), visited: &mut u64) {
        let n = &self.nodes[c];
        *visited += 1;
        for &i in &n.pts {
            let p = self.pts[i];
            let d = (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2);
            if d < best.0 {
                *best = (d, i);
            }
        }
        if n.kids[0] != 0 {
            let mut order: Vec<(f64, usize)> = n
                .kids
                .iter()
                .map(|&k| (Self::box_dist2(&self.nodes[k], q), k))
                .collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (bd, k) in order {
                if bd < best.0 {
                    self.nn(k, q, best, visited);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaf_splits_into_four_once_it_holds_more_than_the_capacity() {
        let pts: Vec<(f64, f64)> = (0..=Q_CAP).map(|i| (i as f64 / 10.0, 0.25)).collect();
        assert_eq!(Quadtree::new(&pts[..Q_CAP]).nodes.len(), 1);
        assert_eq!(Quadtree::new(&pts).nodes.len(), 5);
    }

    #[test]
    fn identical_points_stop_splitting_at_the_depth_limit() {
        // each insert past the capacity pushes the shared leaf one level down, until the limit stops it
        let pts = vec![(0.3, 0.3); Q_CAP + Q_MAX_DEPTH as usize + 5];
        let t = Quadtree::new(&pts);
        assert_eq!(t.nodes.iter().map(|n| n.depth).max(), Some(Q_MAX_DEPTH));
        assert_eq!(t.range(0.3, 0.3, 0.3, 0.3).0.len(), pts.len());
    }
}
