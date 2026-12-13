//! What every layout can do (append rows, project, select, sum a column), the predicates a select takes, and the
//! slotted page that NSM rows and DSM string columns are stored in.

use crate::PAGE;
use crate::meter::Meter;
use crate::row::{Row, Val};

/// A filter on one column.
pub enum Pred {
    /// A numeric value greater than this.
    GtNum(i64),
    /// A text value equal to this.
    EqStr(String),
}

impl Pred {
    pub(crate) fn test(&self, v: &Val) -> bool {
        match (self, v) {
            (Pred::GtNum(t), v) => v.num() > *t,
            (Pred::EqStr(s), Val::S(x)) => s == x,
            _ => false,
        }
    }
}

/// A physical layout of the table. Every read goes through the meter, so the same query can be costed on each.
pub trait Layout {
    fn name(&self) -> String;
    /// Append a row; returns how many distinct pages were written.
    fn insert(&mut self, r: &Row) -> usize;
    /// Seal whatever is still buffered (PAX builds a page at a time).
    fn finish(&mut self) {}
    fn num_pages(&self) -> usize;
    /// The values of columns `cols` for the row ids `rows`, in that order.
    fn project(&self, rows: &[usize], cols: &[usize], m: &mut Meter) -> Vec<Vec<Val>>;
    /// The row ids whose column `col` passes the predicate.
    fn select(&self, col: usize, p: &Pred, m: &mut Meter) -> Vec<usize>;
    /// The wrapping sum of a numeric column.
    fn sum_col(&self, col: usize, m: &mut Meter) -> i64;
}

/// A slotted page: [n u16][offset u16 * n] ... free ... values packed from the back.
pub(crate) struct NPage {
    pub(crate) buf: Vec<u8>,
    pub(crate) n: usize,
    pub(crate) free_end: usize,
}

impl NPage {
    pub(crate) fn new() -> NPage {
        NPage {
            buf: vec![0; PAGE],
            n: 0,
            free_end: PAGE,
        }
    }
    pub(crate) fn append(&mut self, v: &[u8]) -> bool {
        if 2 + 2 * (self.n + 1) + v.len() > self.free_end {
            return false;
        }
        self.free_end -= v.len();
        self.buf[self.free_end..self.free_end + v.len()].copy_from_slice(v);
        let o = 2 + 2 * self.n;
        self.buf[o..o + 2].copy_from_slice(&(self.free_end as u16).to_le_bytes());
        self.n += 1;
        self.buf[0..2].copy_from_slice(&(self.n as u16).to_le_bytes());
        true
    }
}
pub(crate) fn locate(starts: &[usize], r: usize) -> (usize, usize) {
    let p = starts.partition_point(|&s| s <= r) - 1;
    (p, r - starts[p])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slotted_page_takes_values_until_slots_and_data_meet() {
        let mut p = NPage::new();
        let mut n = 0;
        while p.append(&[7u8; 100]) {
            n += 1;
        }
        // 2 bytes of header, then 2 bytes of slot and 100 bytes of data per value.
        assert_eq!(n, (PAGE - 2) / 102);
        assert_eq!(p.n, n);
    }

    #[test]
    fn locate_finds_the_page_and_slot_of_a_row() {
        let starts = [0, 10, 25];
        assert_eq!(locate(&starts, 0), (0, 0));
        assert_eq!(locate(&starts, 12), (1, 2));
        assert_eq!(locate(&starts, 30), (2, 5));
    }
}
