//! The hypertable: one logical table stored as chunks keyed by (time slot, space partition). A scan visits only the
//! chunks a predicate can match (CHUNK EXCLUSION, by a BTreeMap range and the device hash). Old chunks are compressed
//! into segments, a delete decompresses first, and retention drops whole chunks below a floor.

use std::collections::BTreeMap;

use crate::rows::{NEG, Row};
use crate::segment::{SEGMENT_ROWS, Segment};

#[derive(Default, Clone)]
pub(crate) struct Chunk {
    rows: Vec<Row>, // uncompressed rows (all rows, or the staging area of a compressed chunk)
    segments: Vec<Segment>,
}
impl Chunk {
    pub(crate) fn row_count(&self) -> usize {
        self.rows.len() + self.segments.iter().map(|s| s.n).sum::<usize>()
    }
    fn decompress(&mut self) {
        for s in self.segments.drain(..) {
            self.rows.extend(s.decode());
        }
    }
    fn compress(&mut self) {
        self.decompress();
        let mut by_dev: BTreeMap<u32, Vec<(i64, u64)>> = BTreeMap::new();
        for r in self.rows.drain(..) {
            by_dev.entry(r.dev).or_default().push((r.ts, r.bits));
        }
        for (dev, mut pts) in by_dev {
            pts.sort();
            self.segments
                .extend(pts.chunks(SEGMENT_ROWS).map(|c| Segment::encode(dev, c)));
        }
    }
}

#[derive(Default, Debug, Clone)]
pub(crate) struct ScanStats {
    pub(crate) scans: u64,
    pub(crate) chunks_total: u64,
    pub(crate) chunks_scanned: u64,
    pub(crate) segments_seen: u64,
    pub(crate) segments_skipped: u64,
}

pub(crate) struct Hypertable {
    pub(crate) interval: i64,
    space: u32,
    pub(crate) chunks: BTreeMap<(i64, u32), Chunk>,
    pub(crate) floor: i64,
    pub(crate) stats: ScanStats,
    pub(crate) decompress_on_delete: u64,
}
impl Hypertable {
    pub(crate) fn new(interval: i64, space: u32) -> Self {
        Hypertable {
            interval,
            space,
            chunks: BTreeMap::new(),
            floor: NEG,
            stats: ScanStats::default(),
            decompress_on_delete: 0,
        }
    }
    fn space_of(&self, dev: u32) -> u32 {
        (((dev as u64).wrapping_mul(0x9E3779B97F4A7C15) >> 33) % self.space as u64) as u32
    }
    pub(crate) fn insert(&mut self, r: Row) {
        let key = (r.ts.div_euclid(self.interval), self.space_of(r.dev));
        self.chunks.entry(key).or_default().rows.push(r);
    }
    /// Rows with lo <= ts < hi (and device, when given). Chunk exclusion by BTreeMap range + space hash; segment skipping by metadata.
    pub(crate) fn scan(&mut self, lo: i64, hi: i64, dev: Option<u32>) -> Vec<Row> {
        self.stats.scans += 1;
        self.stats.chunks_total += self.chunks.len() as u64;
        let mut out = vec![];
        if lo >= hi {
            return out;
        }
        let (s_lo, s_hi) = (
            lo.div_euclid(self.interval),
            (hi - 1).div_euclid(self.interval),
        );
        let want_space = dev.map(|d| self.space_of(d));
        for (&(_, sp), chunk) in self.chunks.range((s_lo, 0)..=(s_hi, u32::MAX)) {
            if want_space.is_some_and(|w| w != sp) {
                continue;
            }
            self.stats.chunks_scanned += 1;
            out.extend(
                chunk
                    .rows
                    .iter()
                    .filter(|r| r.ts >= lo && r.ts < hi && dev.is_none_or(|d| d == r.dev)),
            );
            for s in &chunk.segments {
                self.stats.segments_seen += 1;
                if s.maxt < lo || s.mint >= hi || dev.is_some_and(|d| d != s.dev) {
                    self.stats.segments_skipped += 1;
                    continue;
                }
                out.extend(s.decode().into_iter().filter(|r| r.ts >= lo && r.ts < hi));
            }
        }
        out
    }
    /// Delete rows in [lo, hi) (optionally one device). Returns the number removed. Compressed chunks are decompressed first.
    pub(crate) fn delete(&mut self, lo: i64, hi: i64, dev: Option<u32>) -> usize {
        let lo = lo.max(self.floor);
        if lo >= hi {
            return 0;
        }
        let (s_lo, s_hi) = (
            lo.div_euclid(self.interval),
            (hi - 1).div_euclid(self.interval),
        );
        let mut removed = 0;
        for (_, chunk) in self.chunks.range_mut((s_lo, 0)..=(s_hi, u32::MAX)) {
            if chunk
                .segments
                .iter()
                .any(|s| s.maxt >= lo && s.mint < hi && dev.is_none_or(|d| d == s.dev))
            {
                chunk.decompress();
                self.decompress_on_delete += 1;
            }
            let before = chunk.rows.len();
            chunk
                .rows
                .retain(|r| !(r.ts >= lo && r.ts < hi && dev.is_none_or(|d| d == r.dev)));
            removed += before - chunk.rows.len();
        }
        removed
    }
    /// Compression policy: (re)compress every chunk that ended at or before `older_than` and has uncompressed rows.
    pub(crate) fn compress_policy(&mut self, older_than: i64) -> usize {
        let interval = self.interval;
        let mut n = 0;
        for (&(slot, _), chunk) in self.chunks.iter_mut() {
            if (slot + 1) * interval <= older_than && !chunk.rows.is_empty() {
                chunk.compress();
                n += 1;
            }
        }
        n
    }
    pub(crate) fn drop_chunks_below(&mut self, floor: i64) -> usize {
        let slot = floor.div_euclid(self.interval);
        let before = self.chunks.len();
        self.chunks.retain(|&(s, _), _| s >= slot);
        self.floor = self.floor.max(floor);
        before - self.chunks.len()
    }
    pub(crate) fn storage(&self) -> (usize, usize) {
        let raw = self.chunks.values().map(|c| c.row_count() * 20).sum();
        let stored = self
            .chunks
            .values()
            .map(|c| c.rows.len() * 20 + c.segments.iter().map(|s| s.bytes()).sum::<usize>())
            .sum();
        (raw, stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, dev: u32) -> Row {
        Row {
            ts,
            dev,
            bits: 1.0f64.to_bits(),
        }
    }

    #[test]
    fn compression_keeps_every_row_and_a_delete_decompresses() {
        let mut ht = Hypertable::new(100, 2);
        (0..300).for_each(|t| ht.insert(row(t, (t % 5) as u32)));
        assert_eq!(
            ht.compress_policy(200),
            4,
            "slots 0 and 1, two space partitions each"
        );
        assert_eq!(ht.scan(0, 300, None).len(), 300);
        assert_eq!(ht.delete(10, 20, Some(3)), 2);
        assert_eq!(ht.decompress_on_delete, 1);
        assert_eq!(ht.scan(0, 300, None).len(), 298);
    }

    #[test]
    fn retention_drops_whole_chunks_and_raises_the_floor() {
        let mut ht = Hypertable::new(100, 1);
        (0..300).step_by(10).for_each(|t| ht.insert(row(t, 0)));
        assert_eq!(
            ht.drop_chunks_below(150),
            1,
            "the chunk [100, 200) is only half below: it stays"
        );
        assert_eq!((ht.floor, ht.scan(0, 300, None).len()), (150, 20));
    }
}
