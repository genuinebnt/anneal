//! The brute-force oracle: it keeps every row ever inserted (rows below the floor stay, they live on in the rollups)
//! and recomputes every scan and aggregate from scratch.

use crate::db::DbError;
use crate::rows::{Buckets, Row, accumulate, time_bucket};

pub(crate) struct Oracle {
    pub(crate) hist: Vec<Row>, // every row ever inserted and not deleted (rows below `floor` stay: they live on in the rollups)
    pub(crate) floor: i64,
    pub(crate) interval: i64,
}
impl Oracle {
    pub(crate) fn insert(&mut self, rows: &[Row]) -> Result<(), DbError> {
        if let Some(r) = rows.iter().find(|r| r.ts < self.floor) {
            return Err(DbError::TooOld {
                ts: r.ts,
                floor: self.floor,
            });
        }
        self.hist.extend_from_slice(rows);
        Ok(())
    }
    pub(crate) fn delete(&mut self, lo: i64, hi: i64, dev: Option<u32>) -> usize {
        let lo = lo.max(self.floor);
        let before = self.hist.len();
        self.hist
            .retain(|r| !(r.ts >= lo && r.ts < hi && dev.is_none_or(|d| d == r.dev)));
        before - self.hist.len()
    }
    pub(crate) fn drop_chunks(&mut self, cutoff: i64) {
        self.floor = self.floor.max(time_bucket(self.interval, cutoff));
    }
    pub(crate) fn raw(&self, lo: i64, hi: i64, dev: Option<u32>) -> Vec<Row> {
        let mut v: Vec<Row> = self
            .hist
            .iter()
            .copied()
            .filter(|r| r.ts >= lo.max(self.floor) && r.ts < hi && dev.is_none_or(|d| d == r.dev))
            .collect();
        v.sort();
        v
    }
    pub(crate) fn cagg(&self, w: i64, lo: i64, hi: i64, dev: Option<u32>) -> Buckets {
        let mut b = Buckets::new();
        for r in self.hist.iter().filter(|r| {
            time_bucket(w, r.ts) >= lo
                && time_bucket(w, r.ts) < hi
                && dev.is_none_or(|d| d == r.dev)
        }) {
            accumulate(&mut b, w, r);
        }
        b
    }
}
