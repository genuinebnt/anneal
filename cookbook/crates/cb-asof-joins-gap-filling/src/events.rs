//! One event of a time series, and how raw input becomes a clean series: the ORDER policy (reject out-of-order
//! rows, or sort them stably) and the DUPLICATE policy for rows with the same timestamp and key (keep, first, last,
//! mean or error).

use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ev {
    pub(crate) ts: i64,
    pub(crate) key: u32,
    pub(crate) val: f64,
}
impl PartialEq for Ev {
    fn eq(&self, o: &Ev) -> bool {
        (self.ts, self.key, self.val.to_bits()) == (o.ts, o.key, o.val.to_bits())
    }
}

// ---------------------------------------------------------------- ordering and duplicate policies
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OrderPolicy {
    Reject,
    Sort,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DupPolicy {
    Keep,
    First,
    Last,
    Mean,
    Error,
}
#[derive(Debug, PartialEq)]
pub(crate) enum NormErr {
    OutOfOrder { index: usize },
    Duplicate { ts: i64, key: u32 },
}
/// Returns rows sorted by ts (stable) with the duplicate policy applied to equal (ts, key) pairs.
pub(crate) fn normalize(
    rows: &[Ev],
    order: OrderPolicy,
    dup: DupPolicy,
) -> Result<Vec<Ev>, NormErr> {
    let mut v = rows.to_vec();
    match order {
        OrderPolicy::Reject => {
            if let Some(i) = (1..v.len()).find(|&i| v[i].ts < v[i - 1].ts) {
                return Err(NormErr::OutOfOrder { index: i });
            }
        }
        OrderPolicy::Sort => v.sort_by_key(|e| e.ts), // stable: equal timestamps keep arrival order
    }
    if dup == DupPolicy::Keep {
        return Ok(v);
    }
    let mut out: Vec<Ev> = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        let j = v[i..]
            .iter()
            .position(|e| e.ts != v[i].ts)
            .map_or(v.len(), |p| i + p);
        let mut slot: HashMap<u32, Vec<f64>> = HashMap::new();
        let mut order_of_keys = vec![];
        for e in &v[i..j] {
            let list = slot.entry(e.key).or_default();
            if list.is_empty() {
                order_of_keys.push(e.key);
            }
            list.push(e.val);
        }
        for k in order_of_keys {
            let vals = &slot[&k];
            let val = match dup {
                DupPolicy::Error if vals.len() > 1 => {
                    return Err(NormErr::Duplicate {
                        ts: v[i].ts,
                        key: k,
                    });
                }
                DupPolicy::First | DupPolicy::Error => vals[0],
                DupPolicy::Last => *vals.last().unwrap(),
                DupPolicy::Mean => {
                    let good: Vec<f64> = vals.iter().copied().filter(|x| !x.is_nan()).collect();
                    if good.is_empty() {
                        f64::NAN
                    } else {
                        good.iter().sum::<f64>() / good.len() as f64
                    }
                }
                DupPolicy::Keep => unreachable!(),
            };
            out.push(Ev {
                ts: v[i].ts,
                key: k,
                val,
            });
        }
        i = j;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts: i64, key: u32, val: f64) -> Ev {
        Ev { ts, key, val }
    }

    #[test]
    fn reject_names_the_first_row_that_goes_back_in_time() {
        let rows = [ev(1, 0, 0.0), ev(4, 0, 0.0), ev(2, 0, 0.0), ev(0, 0, 0.0)];
        assert_eq!(
            normalize(&rows, OrderPolicy::Reject, DupPolicy::Keep),
            Err(NormErr::OutOfOrder { index: 2 })
        );
    }

    #[test]
    fn sort_keeps_arrival_order_for_equal_timestamps() {
        let rows = [ev(7, 1, 1.0), ev(3, 0, 0.0), ev(7, 2, 2.0)];
        let v = normalize(&rows, OrderPolicy::Sort, DupPolicy::Keep).unwrap();
        assert_eq!(v, vec![ev(3, 0, 0.0), ev(7, 1, 1.0), ev(7, 2, 2.0)]);
    }

    #[test]
    fn mean_ignores_nan_and_an_all_nan_group_stays_nan() {
        let rows = [
            ev(1, 0, 2.0),
            ev(1, 0, f64::NAN),
            ev(1, 0, 4.0),
            ev(2, 0, f64::NAN),
        ];
        let v = normalize(&rows, OrderPolicy::Sort, DupPolicy::Mean).unwrap();
        assert_eq!(v[0].val, 3.0);
        assert!(v[1].val.is_nan());
    }
}
