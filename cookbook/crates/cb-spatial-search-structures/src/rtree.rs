//! Section 3: the R-tree, bulk-loaded with Sort-Tile-Recursive: sort by x into slices, sort each slice by y, pack M per
//! node, repeat on the node boxes. It stores rectangles, and a window query returns every one that meets the window.

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub(crate) x0: f64,
    pub(crate) y0: f64,
    pub(crate) x1: f64,
    pub(crate) y1: f64,
}

impl Rect {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect { x0, y0, x1, y1 }
    }
    fn union(a: Rect, b: Rect) -> Rect {
        Rect {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        }
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1
    }
    fn cx(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
    fn cy(&self) -> f64 {
        (self.y0 + self.y1) / 2.0
    }
}
pub(crate) struct RNode {
    mbr: Rect,
    kids: Vec<usize>, // rect ids if leaf, else node ids
    leaf: bool,
}

pub struct RTree {
    rects: Vec<Rect>,
    pub(crate) nodes: Vec<RNode>,
    root: usize,
}

impl RTree {
    /// Sort-Tile-Recursive packing, fan-out m.
    pub fn bulk_load(rects: Vec<Rect>, m: usize) -> Self {
        assert!(
            m >= 2,
            "with a fan-out below 2 the tree never narrows to a root"
        );
        let mut t = RTree {
            rects,
            nodes: vec![],
            root: 0,
        };
        let mut level: Vec<(Rect, usize)> = t
            .rects
            .iter()
            .copied()
            .enumerate()
            .map(|(i, r)| (r, i))
            .collect();
        if level.is_empty() {
            // one empty leaf whose box meets nothing
            let (lo, hi) = (f64::INFINITY, f64::NEG_INFINITY);
            t.nodes.push(RNode {
                mbr: Rect {
                    x0: lo,
                    y0: lo,
                    x1: hi,
                    y1: hi,
                },
                kids: vec![],
                leaf: true,
            });
            return t;
        }
        let mut leaf = true;
        loop {
            let packed = t.pack(level, m, leaf);
            leaf = false;
            if packed.len() == 1 {
                t.root = packed[0].1;
                return t;
            }
            level = packed;
        }
    }
    fn pack(&mut self, mut items: Vec<(Rect, usize)>, m: usize, leaf: bool) -> Vec<(Rect, usize)> {
        let nodes_needed = items.len().div_ceil(m).max(1);
        let slices = (nodes_needed as f64).sqrt().ceil() as usize;
        items.sort_by(|a, b| a.0.cx().total_cmp(&b.0.cx()));
        let mut out = vec![];
        for slice in items.chunks_mut(slices * m) {
            slice.sort_by(|a, b| a.0.cy().total_cmp(&b.0.cy()));
            for group in slice.chunks(m) {
                let mbr = group
                    .iter()
                    .skip(1)
                    .fold(group[0].0, |acc, g| Rect::union(acc, g.0));
                self.nodes.push(RNode {
                    mbr,
                    kids: group.iter().map(|g| g.1).collect(),
                    leaf,
                });
                out.push((mbr, self.nodes.len() - 1));
            }
        }
        out
    }
    pub fn window(&self, w: &Rect) -> (Vec<usize>, u64) {
        let (mut out, mut visited, mut stack) = (vec![], 0, vec![self.root]);
        while let Some(c) = stack.pop() {
            let n = &self.nodes[c];
            visited += 1;
            if !n.mbr.intersects(w) {
                continue;
            }
            for &k in &n.kids {
                if n.leaf {
                    if self.rects[k].intersects(w) {
                        out.push(k);
                    }
                } else {
                    stack.push(k);
                }
            }
        }
        (out, visited)
    }
    pub fn height(&self) -> usize {
        let (mut h, mut c) = (1, self.root);
        while !self.nodes[c].leaf {
            c = self.nodes[c].kids[0];
            h += 1;
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_squares(n: usize) -> Vec<Rect> {
        (0..n)
            .map(|i| Rect::new(i as f64, 0.0, i as f64 + 1.0, 1.0))
            .collect()
    }

    #[test]
    fn a_fan_out_of_m_packs_m_rects_per_leaf() {
        assert_eq!(RTree::bulk_load(unit_squares(16), 16).height(), 1);
        assert_eq!(RTree::bulk_load(unit_squares(17), 16).height(), 2);
        assert_eq!(RTree::bulk_load(unit_squares(300), 4).height(), 5);
    }

    #[test]
    fn rectangles_that_only_touch_the_window_are_returned() {
        let t = RTree::bulk_load(unit_squares(10), 3);
        let (mut got, _) = t.window(&Rect::new(3.0, 0.5, 3.0, 0.5));
        got.sort();
        assert_eq!(got, vec![2, 3]);
    }
}
