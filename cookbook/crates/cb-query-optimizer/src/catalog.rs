//! Stage 1, the catalog and its statistics. A real optimizer never looks at the data while planning: it looks at a
//! compact summary built by ANALYZE. Per column: row count, distinct values (NDV), min and max, the NULL
//! fraction, an equi-height histogram and a most-common-values (MCV) list.

use crate::util::{NULL, Row};

const HIST_BUCKETS: usize = 32;
const MCV_SLOTS: usize = 8;

/// A column: table id `t` and column number `c` in that table.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ColRef {
    pub t: usize,
    pub c: usize,
}

#[derive(Clone)]
pub(crate) struct ColStats {
    pub(crate) ndv: usize,
    pub(crate) min: i64,
    pub(crate) max: i64,
    pub(crate) null_frac: f64,
    /// Equi-HEIGHT histogram: HIST_BUCKETS+1 bounds so every bucket holds the same number of rows. Dense regions get narrow buckets, which is why it
    /// beats equi-width on skewed data.
    hist: Vec<i64>,
    /// Most common values with their frequency (fraction of ALL rows); only values clearly hotter than average are kept.
    pub(crate) mcv: Vec<(i64, f64)>,
}

impl ColStats {
    pub(crate) fn analyze(rows: &[Row], c: usize) -> ColStats {
        let mut vals: Vec<i64> = rows.iter().map(|r| r[c]).filter(|&v| v != NULL).collect();
        vals.sort_unstable();
        let n = rows.len() as f64;
        let mut counts: Vec<(i64, usize)> = Vec::new();
        for &v in &vals {
            match counts.last_mut() {
                Some((k, cnt)) if *k == v => *cnt += 1,
                _ => counts.push((v, 1)),
            }
        }
        let ndv = counts.len().max(1);
        let hist = if vals.is_empty() {
            vec![0; HIST_BUCKETS + 1]
        } else {
            (0..=HIST_BUCKETS)
                .map(|i| vals[i * (vals.len() - 1) / HIST_BUCKETS])
                .collect()
        };
        let avg = vals.len() as f64 / ndv as f64;
        counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mcv = counts
            .iter()
            .take(MCV_SLOTS)
            .filter(|(_, k)| *k as f64 > 1.25 * avg)
            .map(|&(v, k)| (v, k as f64 / n))
            .collect();
        ColStats {
            ndv,
            min: vals.first().copied().unwrap_or(0),
            max: vals.last().copied().unwrap_or(0),
            null_frac: if rows.is_empty() {
                0.0
            } else {
                1.0 - vals.len() as f64 / n
            },
            hist,
            mcv,
        }
    }

    /// Fraction of NON-NULL rows with value <= v, interpolating linearly inside the bucket (the "uniform within a bucket" assumption).
    pub(crate) fn frac_le(&self, v: i64) -> f64 {
        let (h, b) = (&self.hist, HIST_BUCKETS);
        if v < h[0] {
            return 0.0;
        }
        if v >= h[b] {
            return 1.0;
        }
        let i = h[..b].partition_point(|&x| x <= v) - 1;
        let (lo, hi) = (h[i] as f64, h[i + 1] as f64);
        ((i as f64 + (v as f64 - lo + 1.0) / (hi - lo + 1.0)) / b as f64).min(1.0)
    }
}

#[derive(Clone)]
pub(crate) struct TableMeta {
    pub(crate) name: String,
    pub(crate) cols: Vec<String>,
    pub(crate) rows: usize,
    pub(crate) stats: Vec<ColStats>,
    pub(crate) indexed: Vec<usize>,
}

/// What the planner knows about the tables: names, columns, row counts, indexes and statistics. Never the rows.
#[derive(Clone)]
pub struct Catalog {
    pub(crate) tables: Vec<TableMeta>,
    pub(crate) use_mcv: bool,
}

pub(crate) const DEFAULT_SEL: f64 = 0.33; // what real systems fall back to for predicates they cannot analyse
pub(crate) const MIN_SEL: f64 = 1e-9;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_counts_nulls_and_keeps_only_clearly_hot_values() {
        // 0 is hot (half the rows), 1..=50 appear once each, and 10 rows are NULL
        let mut rows: Vec<Row> = (0..60).map(|_| vec![0]).collect();
        rows.extend((1..=50).map(|v| vec![v]));
        rows.extend((0..10).map(|_| vec![NULL]));
        let s = ColStats::analyze(&rows, 0);
        assert_eq!((s.ndv, s.min, s.max), (51, 0, 50));
        assert!((s.null_frac - 10.0 / 120.0).abs() < 1e-12);
        assert_eq!(
            s.mcv,
            vec![(0, 60.0 / 120.0)],
            "only the hot value is an MCV"
        );
    }

    #[test]
    fn the_histogram_is_equi_height_so_a_dense_region_gets_narrow_buckets() {
        // 900 rows in 0..9, then 100 rows spread over 1000..100_000
        let mut rows: Vec<Row> = (0..900).map(|i| vec![i % 9]).collect();
        rows.extend((0..100).map(|i| vec![1000 + i * 990]));
        let s = ColStats::analyze(&rows, 0);
        let inside_dense = s.hist.iter().filter(|&&b| b < 9).count();
        assert!(
            inside_dense >= 28,
            "most bounds sit where most rows are: {:?}",
            s.hist
        );
        assert!(
            (s.frac_le(8) - 0.9).abs() < 0.05,
            "frac_le(8) = {}",
            s.frac_le(8)
        );
    }
}
