//! The database facade: inserts and deletes that log invalidations, refresh of every aggregate, and retention that
//! refreshes first, so the rollup keeps the history the raw data loses.

use crate::cagg::Cagg;
use crate::hypertable::Hypertable;
use crate::rows::{Row, time_bucket};

#[derive(Debug, PartialEq)]
pub(crate) enum DbError {
    TooOld { ts: i64, floor: i64 },
}
pub(crate) struct Db {
    pub(crate) ht: Hypertable,
    pub(crate) caggs: Vec<Cagg>,
}
impl Db {
    pub(crate) fn new(interval: i64, space: u32, widths: &[i64]) -> Db {
        assert!(
            widths.iter().all(|w| interval % w == 0),
            "a bucket must not straddle a chunk boundary"
        );
        Db {
            ht: Hypertable::new(interval, space),
            caggs: widths.iter().map(|&w| Cagg::new(w)).collect(),
        }
    }
    pub(crate) fn insert(&mut self, rows: &[Row]) -> Result<(), DbError> {
        if let Some(r) = rows.iter().find(|r| r.ts < self.ht.floor) {
            return Err(DbError::TooOld {
                ts: r.ts,
                floor: self.ht.floor,
            });
        }
        for r in rows {
            self.ht.insert(*r);
            self.caggs.iter_mut().for_each(|c| c.invalidate(r.ts, r.ts));
        }
        Ok(())
    }
    pub(crate) fn delete(&mut self, lo: i64, hi: i64, dev: Option<u32>) -> usize {
        let lo = lo.max(self.ht.floor);
        let n = self.ht.delete(lo, hi, dev);
        self.caggs.iter_mut().for_each(|c| c.invalidate(lo, hi - 1));
        n
    }
    pub(crate) fn refresh_all(&mut self, end: i64) {
        for c in &mut self.caggs {
            c.refresh(&mut self.ht, end);
        }
    }
    /// Retention. Materialise first: the rollup must keep what the raw table is about to lose.
    pub(crate) fn drop_chunks(&mut self, cutoff: i64) -> usize {
        let floor = time_bucket(self.ht.interval, cutoff);
        if floor <= self.ht.floor {
            return 0;
        }
        self.refresh_all(floor);
        self.ht.drop_chunks_below(floor)
    }
}
