//! DSM, the column store: one file of pages per column, fixed-width values packed densely, strings in slotted column
//! pages. Row i is value i of every column, so a tuple costs one page per column and a column scan reads only its own.

use std::collections::HashSet;

use crate::layout::{Layout, NPage, Pred, locate};
use crate::meter::Meter;
use crate::row::{Row, Val, decode_fixed, text};
use crate::{NCOLS, PAGE, WIDTH};

enum Col {
    Fixed {
        w: usize,
        pages: Vec<Vec<u8>>,
        n: usize,
    },
    Var {
        pages: Vec<NPage>,
        starts: Vec<usize>,
        total: usize,
    },
}

/// The column store.
pub struct Dsm {
    cols: Vec<Col>,
}

impl Dsm {
    pub fn new() -> Dsm {
        let mut cols: Vec<Col> = WIDTH
            .iter()
            .map(|&w| Col::Fixed {
                w,
                pages: Vec::new(),
                n: 0,
            })
            .collect();
        cols.push(Col::Var {
            pages: Vec::new(),
            starts: Vec::new(),
            total: 0,
        });
        cols.push(Col::Var {
            pages: Vec::new(),
            starts: Vec::new(),
            total: 0,
        });
        Dsm { cols }
    }
    fn value(&self, c: usize, r: usize, m: &mut Meter) -> Val {
        match &self.cols[c] {
            Col::Fixed { w, pages, .. } => {
                let cap = PAGE / w;
                let (p, i) = (r / cap, r % cap);
                decode_fixed(c, m.rd(c, p, &pages[p], i * w, *w))
            }
            Col::Var { pages, starts, .. } => {
                let (p, s) = locate(starts, r);
                let pg = &pages[p];
                let off = m.u16(c, p, &pg.buf, 2 + 2 * s);
                let end = if s == 0 {
                    PAGE
                } else {
                    m.u16(c, p, &pg.buf, 2 + 2 * (s - 1))
                };
                text(m.rd(c, p, &pg.buf, off, end - off))
            }
        }
    }
    /// Read a whole column page-by-page, calling `f(row, value)`. Reads exactly the bytes a scan needs.
    fn scan(&self, c: usize, m: &mut Meter, f: &mut dyn FnMut(usize, Val)) {
        match &self.cols[c] {
            Col::Fixed { w, pages, n } => {
                let cap = PAGE / w;
                for (p, page) in pages.iter().enumerate() {
                    let cnt = cap.min(n - p * cap);
                    let bytes = m.rd(c, p, page, 0, cnt * w);
                    for (i, ch) in bytes.chunks(*w).enumerate() {
                        f(p * cap + i, decode_fixed(c, ch));
                    }
                }
            }
            Col::Var { pages, starts, .. } => {
                for (p, pg) in pages.iter().enumerate() {
                    let offs = m.rd(c, p, &pg.buf, 0, 2 + 2 * pg.n).to_vec();
                    let data = m.rd(c, p, &pg.buf, pg.free_end, PAGE - pg.free_end);
                    for s in 0..pg.n {
                        let off = u16::from_le_bytes([offs[2 + 2 * s], offs[3 + 2 * s]]) as usize;
                        let end = if s == 0 {
                            PAGE
                        } else {
                            u16::from_le_bytes([offs[2 * s], offs[2 * s + 1]]) as usize
                        };
                        f(
                            starts[p] + s,
                            text(&data[off - pg.free_end..end - pg.free_end]),
                        );
                    }
                }
            }
        }
    }
}

impl Layout for Dsm {
    fn name(&self) -> String {
        "DSM".into()
    }
    fn insert(&mut self, r: &Row) -> usize {
        let mut touched = HashSet::new();
        for c in 0..NCOLS {
            match &mut self.cols[c] {
                Col::Fixed { w, pages, n } => {
                    let cap = PAGE / *w;
                    if *n % cap == 0 {
                        pages.push(vec![0; PAGE]);
                    }
                    let (p, i) = (*n / cap, *n % cap);
                    pages[p][i * *w..(i + 1) * *w].copy_from_slice(&r.fixed(c));
                    *n += 1;
                    touched.insert((c, p));
                }
                Col::Var {
                    pages,
                    starts,
                    total,
                } => {
                    let v = if c == 3 {
                        r.cat.as_bytes()
                    } else {
                        r.name.as_bytes()
                    };
                    if pages.last_mut().is_none_or(|p| !p.append(v)) {
                        starts.push(*total);
                        let mut p = NPage::new();
                        assert!(p.append(v));
                        pages.push(p);
                    }
                    *total += 1;
                    touched.insert((c, pages.len() - 1));
                }
            }
        }
        touched.len()
    }
    fn num_pages(&self) -> usize {
        self.cols
            .iter()
            .map(|c| match c {
                Col::Fixed { pages, .. } => pages.len(),
                Col::Var { pages, .. } => pages.len(),
            })
            .sum()
    }
    fn project(&self, rows: &[usize], cols: &[usize], m: &mut Meter) -> Vec<Vec<Val>> {
        rows.iter()
            .map(|&r| cols.iter().map(|&c| self.value(c, r, m)).collect())
            .collect()
    }
    fn select(&self, col: usize, pred: &Pred, m: &mut Meter) -> Vec<usize> {
        let mut out = Vec::new();
        self.scan(col, m, &mut |r, v| {
            if pred.test(&v) {
                out.push(r);
            }
        });
        out
    }
    fn sum_col(&self, col: usize, m: &mut Meter) -> i64 {
        let mut sum = 0i64;
        self.scan(col, m, &mut |_, v| sum = sum.wrapping_add(v.num()));
        sum
    }
}

impl Default for Dsm {
    fn default() -> Dsm {
        Dsm::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::sample_rows;

    #[test]
    fn an_insert_writes_one_page_per_column() {
        let mut l = Dsm::new();
        assert_eq!(l.insert(&sample_rows(1)[0]), NCOLS);
    }

    #[test]
    fn a_tuple_costs_one_page_per_column_and_a_column_scan_only_its_own() {
        let rows = sample_rows(3000);
        let mut l = Dsm::new();
        rows.iter().for_each(|r| _ = l.insert(r));
        let mut m = Meter::default();
        l.project(&[1234], &[0, 1, 2, 3, 4], &mut m);
        assert_eq!(m.pages(), NCOLS);
        let mut m = Meter::default();
        l.sum_col(1, &mut m); // qty: 4-byte values, 1024 to a page
        assert_eq!(m.pages(), 3000usize.div_ceil(PAGE / 4));
    }
}
