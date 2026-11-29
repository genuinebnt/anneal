//! NSM, the row store: a slotted page of whole rows. Reading one full tuple touches one page; scanning one column
//! still drags every row's other columns through the cache.

use crate::WIDTH;
use crate::layout::{Layout, NPage, Pred, locate};
use crate::meter::Meter;
use crate::row::{Row, Val, decode_fixed, text};

/// The row store.
pub struct Nsm {
    pages: Vec<NPage>,
    starts: Vec<usize>,
    total: usize,
}

impl Nsm {
    pub fn new() -> Nsm {
        Nsm {
            pages: Vec::new(),
            starts: Vec::new(),
            total: 0,
        }
    }
    fn field(m: &mut Meter, p: usize, buf: &[u8], off: usize, c: usize) -> Val {
        match c {
            0..=2 => {
                let o = off + [0, 8, 12][c];
                decode_fixed(c, m.rd(0, p, buf, o, WIDTH[c]))
            }
            3 => {
                let n = m.rd(0, p, buf, off + 20, 1)[0] as usize;
                text(m.rd(0, p, buf, off + 21, n))
            }
            _ => {
                let cl = m.rd(0, p, buf, off + 20, 1)[0] as usize;
                let no = off + 21 + cl;
                let n = m.u16(0, p, buf, no);
                text(m.rd(0, p, buf, no + 2, n))
            }
        }
    }
    fn row_off(m: &mut Meter, p: usize, page: &NPage, s: usize) -> usize {
        m.u16(0, p, &page.buf, 2 + 2 * s)
    }
}

impl Layout for Nsm {
    fn name(&self) -> String {
        "NSM".into()
    }
    fn insert(&mut self, r: &Row) -> usize {
        let bytes = r.encode();
        if self.pages.last_mut().is_none_or(|p| !p.append(&bytes)) {
            self.starts.push(self.total);
            let mut p = NPage::new();
            assert!(p.append(&bytes));
            self.pages.push(p);
        }
        self.total += 1;
        1
    }
    fn num_pages(&self) -> usize {
        self.pages.len()
    }
    fn project(&self, rows: &[usize], cols: &[usize], m: &mut Meter) -> Vec<Vec<Val>> {
        rows.iter()
            .map(|&r| {
                let (p, s) = locate(&self.starts, r);
                let off = Nsm::row_off(m, p, &self.pages[p], s);
                cols.iter()
                    .map(|&c| Nsm::field(m, p, &self.pages[p].buf, off, c))
                    .collect()
            })
            .collect()
    }
    fn select(&self, col: usize, pred: &Pred, m: &mut Meter) -> Vec<usize> {
        let mut out = Vec::new();
        for (p, page) in self.pages.iter().enumerate() {
            for s in 0..page.n {
                let off = Nsm::row_off(m, p, page, s);
                if pred.test(&Nsm::field(m, p, &page.buf, off, col)) {
                    out.push(self.starts[p] + s);
                }
            }
        }
        out
    }
    fn sum_col(&self, col: usize, m: &mut Meter) -> i64 {
        let mut sum = 0i64;
        for (p, page) in self.pages.iter().enumerate() {
            for s in 0..page.n {
                let off = Nsm::row_off(m, p, page, s);
                sum = sum.wrapping_add(Nsm::field(m, p, &page.buf, off, col).num());
            }
        }
        sum
    }
}

impl Default for Nsm {
    fn default() -> Nsm {
        Nsm::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::sample_rows;

    #[test]
    fn a_full_tuple_is_one_page_and_reads_back_exactly() {
        let rows = sample_rows(500);
        let mut l = Nsm::new();
        rows.iter().for_each(|r| _ = l.insert(r));
        let mut m = Meter::default();
        let got = l.project(&[321], &[0, 1, 2, 3, 4], &mut m);
        let want: Vec<Val> = (0..5).map(|c| rows[321].val(c)).collect();
        assert_eq!(got, vec![want]);
        assert_eq!(m.pages(), 1);
    }

    #[test]
    fn a_column_sum_still_reads_every_page() {
        let rows = sample_rows(2000);
        let mut l = Nsm::new();
        rows.iter().for_each(|r| _ = l.insert(r));
        let mut m = Meter::default();
        let want = rows.iter().fold(0i64, |a, r| a.wrapping_add(r.price));
        assert_eq!(l.sum_col(2, &mut m), want);
        assert_eq!(m.pages(), l.num_pages());
    }
}
