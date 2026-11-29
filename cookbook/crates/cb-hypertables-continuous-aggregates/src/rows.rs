//! A row `(ts, device, value)`, `time_bucket`, and the per-bucket aggregate (count, sum, min, max, last) that the
//! continuous aggregate stores and the oracle recomputes.

use std::collections::BTreeMap;

pub(crate) const NEG: i64 = -(1 << 40);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Row {
    pub(crate) ts: i64,
    pub(crate) dev: u32,
    pub(crate) bits: u64, // f64 bits
}
impl Row {
    fn val(&self) -> f64 {
        f64::from_bits(self.bits)
    }
}
pub(crate) fn time_bucket(w: i64, ts: i64) -> i64 {
    ts.div_euclid(w) * w
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AggRow {
    pub(crate) count: u64,
    pub(crate) sum: f64,
    min: f64,
    max: f64,
    last: (i64, u64), // (ts, bits) with the largest (ts, bits): deterministic even with equal timestamps
}
impl AggRow {
    fn first(r: &Row) -> AggRow {
        AggRow {
            count: 1,
            sum: r.val(),
            min: r.val(),
            max: r.val(),
            last: (r.ts, r.bits),
        }
    }
    fn add(&mut self, r: &Row) {
        self.count += 1;
        self.sum += r.val();
        self.min = self.min.min(r.val());
        self.max = self.max.max(r.val());
        self.last = self.last.max((r.ts, r.bits));
    }
    /// AVG is not stored: it is derived from `sum` and `count`, which is why both are kept. No check reads it.
    #[allow(dead_code)]
    fn avg(&self) -> f64 {
        self.sum / self.count as f64
    }
}
pub(crate) type Buckets = BTreeMap<(i64, u32), AggRow>;
pub(crate) fn accumulate(b: &mut Buckets, w: i64, r: &Row) {
    match b.get_mut(&(time_bucket(w, r.ts), r.dev)) {
        Some(a) => a.add(r),
        None => {
            b.insert((time_bucket(w, r.ts), r.dev), AggRow::first(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_bucket_floors_negative_times_too() {
        assert_eq!(
            [-11, -10, -1, 0, 9, 10].map(|t| time_bucket(10, t)),
            [-20, -10, -10, 0, 0, 10]
        );
    }

    #[test]
    fn last_is_the_largest_ts_then_the_largest_bits() {
        let r = |ts, v: f64| Row {
            ts,
            dev: 0,
            bits: v.to_bits(),
        };
        let mut a = AggRow::first(&r(5, 1.0));
        a.add(&r(7, 2.0));
        a.add(&r(7, 3.0));
        a.add(&r(6, 9.0));
        assert_eq!((a.count, a.sum, a.min, a.max), (4, 15.0, 1.0, 9.0));
        assert_eq!(a.last, (7, 3.0f64.to_bits()));
        assert_eq!(a.avg(), 3.75);
    }
}
