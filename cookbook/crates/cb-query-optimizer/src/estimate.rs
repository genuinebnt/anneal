//! Stage 2, cardinality estimation: the selectivity of `=`, `<`, ranges and IN from the statistics, AND under the
//! independence assumption, OR by inclusion-exclusion, and the q-error that measures how far off an estimate is.

use std::collections::BTreeMap;

use crate::catalog::{Catalog, ColRef, ColStats, DEFAULT_SEL, MIN_SEL};
use crate::expr::Expr::*;
use crate::expr::{BinOp, Expr, col_lit, conjuncts};
use crate::util::NULL;

impl Catalog {
    fn stats(&self, c: ColRef) -> &ColStats {
        &self.tables[c.t].stats[c.c]
    }
    pub(crate) fn name(&self, c: ColRef) -> String {
        format!("{}.{}", self.tables[c.t].name, self.tables[c.t].cols[c.c])
    }

    /// P(col = v). With MCV: hot values use their measured frequency, the rest share the leftover mass over the leftover NDV. Without MCV: 1/ndv (uniformity).
    fn eq_sel(&self, c: ColRef, v: i64) -> f64 {
        let s = self.stats(c);
        if v < s.min || v > s.max {
            return 0.0;
        }
        let nn = 1.0 - s.null_frac;
        if !self.use_mcv {
            return nn / s.ndv as f64;
        }
        if let Some(&(_, f)) = s.mcv.iter().find(|m| m.0 == v) {
            return f;
        }
        let hot: f64 = s.mcv.iter().map(|m| m.1).sum();
        (nn - hot).max(0.0) / (s.ndv - s.mcv.len()).max(1) as f64
    }

    /// P(lo <= col <= hi) from the histogram: difference of two CDF lookups.
    pub(crate) fn range_sel(&self, c: ColRef, lo: i64, hi: i64) -> f64 {
        if lo > hi {
            return 0.0;
        }
        if lo == hi {
            return self.eq_sel(c, lo);
        }
        let s = self.stats(c);
        (1.0 - s.null_frac) * (s.frac_le(hi) - s.frac_le(lo - 1)).max(0.0)
    }

    /// Selectivity of one predicate (fraction of rows kept).
    pub(crate) fn sel(&self, e: &Expr) -> f64 {
        let s = match e {
            Lit(v) => (*v != 0) as i64 as f64,
            And(..) => self.sel_conj(&conjuncts(e)),
            Or(a, b) => {
                let (x, y) = (self.sel(a), self.sel(b));
                x + y - x * y
            } // inclusion-exclusion
            In(x, vs) => match &**x {
                Col(c) => {
                    let mut d = vs.clone();
                    d.sort();
                    d.dedup();
                    d.iter().map(|&v| self.eq_sel(*c, v)).sum::<f64>().min(1.0)
                }
                _ => DEFAULT_SEL,
            },
            Bin(op, a, b) => match (col_lit(e), &**a, &**b) {
                (Some((c, BinOp::Eq, v)), ..) => self.eq_sel(c, v),
                (Some((c, BinOp::Ne, v)), ..) => {
                    (1.0 - self.stats(c).null_frac - self.eq_sel(c, v)).max(0.0)
                }
                (Some((c, op, v)), ..) => {
                    let (lo, hi) = bounds(op, v);
                    self.range_sel(c, lo, hi)
                }
                // equi-join (or same-table col = col): 1 / max(ndv_l, ndv_r), assuming containment of value sets
                (None, Col(x), Col(y)) if *op == BinOp::Eq => {
                    1.0 / self.stats(*x).ndv.max(self.stats(*y).ndv) as f64
                }
                _ => DEFAULT_SEL,
            },
            Col(_) => DEFAULT_SEL,
        };
        s.clamp(MIN_SEL, 1.0)
    }

    /// AND: multiply (INDEPENDENCE assumption, wrong for correlated columns), except that several range bounds on ONE column are merged into one range
    /// (otherwise `x > 10 AND x < 20` would be estimated as two independent predicates).
    pub(crate) fn sel_conj(&self, list: &[Expr]) -> f64 {
        let mut ranges: BTreeMap<ColRef, (i64, i64)> = BTreeMap::new();
        let mut rest = 1.0;
        for e in list {
            match col_lit(e) {
                Some((c, op, v)) if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => {
                    let (lo, hi) = bounds(op, v);
                    let r = ranges.entry(c).or_insert((NULL + 1, i64::MAX));
                    *r = (r.0.max(lo), r.1.min(hi));
                }
                _ => rest *= self.sel(e),
            }
        }
        let rs: f64 = ranges
            .iter()
            .map(|(c, (lo, hi))| self.range_sel(*c, *lo, *hi).clamp(MIN_SEL, 1.0))
            .product();
        (rest * rs).clamp(MIN_SEL, 1.0)
    }
}

/// An inclusive range that holds nothing.
pub(crate) const NO_VALUES: (i64, i64) = (1, 0);

/// Inclusive integer range implied by `col op v` (NULL+1 is the smallest real value).
/// A comparison with NULL keeps nothing, and so does `col > i64::MAX`; both must stay empty when ranges are intersected.
pub(crate) fn bounds(op: BinOp, v: i64) -> (i64, i64) {
    if v == NULL {
        return NO_VALUES;
    }
    match op {
        BinOp::Lt => (NULL + 1, v - 1),
        BinOp::Le => (NULL + 1, v),
        BinOp::Gt => v.checked_add(1).map_or(NO_VALUES, |lo| (lo, i64::MAX)),
        BinOp::Ge => (v, i64::MAX),
        _ => (v, v),
    }
}

/// q-error = max(est/actual, actual/est), both clamped to >= 1 row; 1.0 is perfect, and it is symmetric for over/under-estimation.
pub(crate) fn q_error(est: f64, actual: f64) -> f64 {
    let (e, a) = (est.max(1.0), actual.max(1.0));
    (e / a).max(a / e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{make_db, spec};
    use crate::expr::{and2, bin, col, or2};
    use crate::util::Row;

    fn two_column_db() -> crate::data::Db {
        // a = i % 10, b = i % 4: independent columns, 400 rows
        let rows: Vec<Row> = (0..400).map(|i| vec![i % 10, i % 4]).collect();
        make_db(vec![spec("t", &["a", "b"], &[], rows)])
    }

    #[test]
    fn and_multiplies_and_or_uses_inclusion_exclusion() {
        let db = two_column_db();
        let a = bin(BinOp::Lt, col(0, 0), Lit(5));
        let b = bin(BinOp::Eq, col(0, 1), Lit(0));
        let (sa, sb) = (db.cat.sel(&a), db.cat.sel(&b));
        let and = db.cat.sel(&and2(a.clone(), b.clone()));
        let or = db.cat.sel(&or2(a, b));
        assert!(
            (and - sa * sb).abs() < 1e-12,
            "independence: {and} vs {sa} * {sb}"
        );
        assert!((or - (sa + sb - sa * sb)).abs() < 1e-12);
    }

    #[test]
    fn q_error_is_symmetric_and_one_when_exact() {
        assert_eq!(q_error(100.0, 100.0), 1.0);
        assert_eq!(q_error(10.0, 100.0), q_error(100.0, 10.0));
        assert_eq!(
            q_error(0.0, 0.5),
            1.0,
            "both sides count as at least one row"
        );
    }

    #[test]
    fn bounds_turn_a_comparison_into_an_inclusive_range() {
        assert_eq!(bounds(BinOp::Lt, 10), (NULL + 1, 9));
        assert_eq!(bounds(BinOp::Ge, 10), (10, i64::MAX));
        assert_eq!(bounds(BinOp::Eq, 10), (10, 10));
        assert_eq!(bounds(BinOp::Gt, i64::MAX), NO_VALUES);
    }
}
