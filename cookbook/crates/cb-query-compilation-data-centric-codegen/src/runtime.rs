//! What every engine except the oracle shares at run time: the GROUP BY state they all feed, and the dispatch counters.
//! `indirect` counts calls through a vtable or a boxed closure, `switch` counts interpreter `match` dispatches. Both
//! are counted only in the `const COUNT: bool = true` instantiation, so the timed runs carry no counters.

use std::collections::HashMap;

use crate::plan::{Agg, AggFn, V};

#[derive(Clone, Copy, Default)]
struct Acc {
    n: i64,
    v: V,
}
pub(crate) struct AggState {
    fns: Vec<AggFn>,
    grouped: bool,
    groups: HashMap<Vec<V>, Vec<Acc>>, // NULL is an ordinary group key (SQL GROUP BY puts NULLs together)
}
impl AggState {
    pub(crate) fn new(a: &Agg) -> AggState {
        AggState {
            fns: a.aggs.iter().map(|(f, _)| *f).collect(),
            grouped: !a.group.is_empty(),
            groups: HashMap::new(),
        }
    }
    #[inline]
    pub(crate) fn update(&mut self, key: &[V], args: &[V]) {
        if !self.groups.contains_key(key) {
            self.groups
                .insert(key.to_vec(), vec![Acc::default(); self.fns.len()]);
        }
        let accs = self.groups.get_mut(key).unwrap();
        for ((acc, f), &a) in accs.iter_mut().zip(&self.fns).zip(args) {
            match (f, a) {
                (AggFn::CountStar, _) => acc.n += 1,
                (_, None) => {} // every other aggregate ignores NULL inputs
                (AggFn::Count, Some(_)) => acc.n += 1,
                (AggFn::Sum, Some(x)) => acc.v = Some(acc.v.unwrap_or(0).wrapping_add(x)),
                (AggFn::Min, Some(x)) => acc.v = Some(acc.v.map_or(x, |m| m.min(x))),
                (AggFn::Max, Some(x)) => acc.v = Some(acc.v.map_or(x, |m| m.max(x))),
            }
        }
    }
    pub(crate) fn finish(mut self) -> Vec<Vec<V>> {
        if !self.grouped && self.groups.is_empty() {
            self.groups
                .insert(vec![], vec![Acc::default(); self.fns.len()]); // global aggregate of nothing: one row
        }
        let fns = self.fns;
        self.groups
            .into_iter()
            .map(|(mut k, accs)| {
                k.extend(accs.iter().zip(&fns).map(|(a, f)| match f {
                    AggFn::CountStar | AggFn::Count => Some(a.n),
                    _ => a.v, // SUM / MIN / MAX of no non-NULL value is NULL
                }));
                k
            })
            .collect()
    }
}
pub(crate) fn sorted(mut rows: Vec<Vec<V>>) -> Vec<Vec<V>> {
    rows.sort();
    rows
}

/// A hash table in flat row storage, as the closure and bytecode engines build it: key -> row numbers, and row n lives
/// at `rows[n*w .. (n+1)*w]`.
pub(crate) type FlatTable = (HashMap<i64, Vec<u32>>, Vec<V>);

#[derive(Default, Clone, Copy)]
pub(crate) struct Stats {
    pub(crate) indirect: u64,
    pub(crate) switch: u64,
    pub(crate) pred_evals: u64, // conjuncts evaluated
}
#[inline(always)]
pub(crate) fn ind<const C: bool>(s: &mut Stats) {
    if C {
        s.indirect += 1;
    }
}
#[inline(always)]
pub(crate) fn sw<const C: bool>(s: &mut Stats) {
    if C {
        s.switch += 1;
    }
}
