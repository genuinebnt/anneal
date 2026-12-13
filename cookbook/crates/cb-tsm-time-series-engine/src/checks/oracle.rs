//! The brute-force oracle: one ordered map per label set, no index, no blocks, no WAL. The workloads compare the
//! engine with it after every batch of operations.

use std::collections::BTreeMap;

use crate::disk::EngineError;
use crate::matchers::{Labels, Matcher, label_value};

pub(crate) struct Oracle {
    data: BTreeMap<Labels, BTreeMap<i64, u64>>,
    pub(crate) floor: i64,
}
impl Oracle {
    pub(crate) fn new() -> Self {
        Oracle {
            data: BTreeMap::new(),
            floor: i64::MIN,
        }
    }
    pub(crate) fn write(&mut self, batch: &[(Labels, i64, f64)]) -> Result<(), EngineError> {
        if let Some((_, t, _)) = batch.iter().find(|(_, t, _)| *t < self.floor) {
            return Err(EngineError::TooOld {
                ts: *t,
                floor: self.floor,
            });
        }
        for (l, t, v) in batch {
            self.data
                .entry(l.clone())
                .or_default()
                .insert(*t, v.to_bits());
        }
        Ok(())
    }
    fn selected(&self, ms: &[Matcher]) -> Vec<Labels> {
        self.data
            .keys()
            .filter(|l| ms.iter().all(|m| m.matches(label_value(l, &m.name))))
            .cloned()
            .collect()
    }
    pub(crate) fn delete(&mut self, ms: &[Matcher], mint: i64, maxt: i64) {
        for l in self.selected(ms) {
            self.data
                .get_mut(&l)
                .unwrap()
                .retain(|&t, _| t < mint || t > maxt);
        }
    }
    pub(crate) fn retention(&mut self, cutoff: i64) {
        if cutoff > self.floor {
            self.floor = cutoff;
            self.data
                .values_mut()
                .for_each(|m| m.retain(|&t, _| t >= cutoff));
        }
    }
    pub(crate) fn query_raw(
        &self,
        ms: &[Matcher],
        mint: i64,
        maxt: i64,
    ) -> Vec<(Labels, Vec<(i64, u64)>)> {
        let lo = mint.max(self.floor);
        let mut out: Vec<_> = self
            .selected(ms)
            .into_iter()
            .map(|l| {
                let pts: Vec<(i64, u64)> = self.data[&l]
                    .iter()
                    .filter(|&(&t, _)| t >= lo && t <= maxt)
                    .map(|(&t, &v)| (t, v))
                    .collect();
                (l, pts)
            })
            .filter(|(_, p)| !p.is_empty())
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}
