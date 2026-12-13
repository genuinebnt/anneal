//! Section 4: the uniform grid (spatial hash) with the cell size set to the query radius: a fixed-radius query inspects
//! only the 3x3 cells around the query.

use std::collections::HashMap;

pub struct Grid<'a> {
    pts: &'a [(f64, f64)],
    cell: f64,
    pub(crate) cells: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Grid<'a> {
    pub fn new(pts: &'a [(f64, f64)], cell: f64) -> Self {
        assert!(
            cell > 0.0 && cell.is_finite(),
            "the cell size must be positive"
        );
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in pts.iter().enumerate() {
            cells.entry(Self::key(*p, cell)).or_default().push(i);
        }
        Grid { pts, cell, cells }
    }
    fn key(p: (f64, f64), cell: f64) -> (i64, i64) {
        ((p.0 / cell).floor() as i64, (p.1 / cell).floor() as i64)
    }
    /// All points within distance r <= cell of q (r must not exceed the cell size).
    pub fn within(&self, q: (f64, f64), r: f64) -> Vec<usize> {
        assert!((0.0..=self.cell).contains(&r));
        let (cx, cy) = Self::key(q, self.cell);
        let mut out = vec![];
        for dx in -1..=1 {
            for dy in -1..=1 {
                // a query very far out lands on the last cell number there is: it has no neighbour beyond it
                let (Some(x), Some(y)) = (cx.checked_add(dx), cy.checked_add(dy)) else {
                    continue;
                };
                if let Some(v) = self.cells.get(&(x, y)) {
                    out.extend(v.iter().copied().filter(|&i| {
                        (self.pts[i].0 - q.0).powi(2) + (self.pts[i].1 - q.1).powi(2) <= r * r
                    }));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_in_the_next_cell_are_found() {
        let pts = [(0.099, 0.5), (0.101, 0.5), (0.5, 0.5)];
        let grid = Grid::new(&pts, 0.1);
        assert_eq!(grid.cells.len(), 3);
        assert_eq!(grid.within((0.099, 0.5), 0.01), vec![0, 1]);
    }

    #[test]
    fn a_radius_of_zero_finds_only_the_same_spot() {
        let pts = [(0.25, 0.25), (0.25, 0.25), (0.26, 0.25)];
        assert_eq!(Grid::new(&pts, 0.05).within((0.25, 0.25), 0.0), vec![0, 1]);
    }
}
