//! Maintenance: flush the head into a block, compact overlapping blocks (recording their `parents`), retention by
//! a durable floor, and deletes with tombstones.

use std::collections::BTreeMap;

use crate::codec::encode_chunk;
use crate::disk::{Block, EngineError, Failpoint, Record, encode_record};
use crate::engine::Engine;
use crate::matchers::{Labels, Matcher};

impl Engine {
    // ---- maintenance
    fn rewrite_wal(&mut self) {
        let series: Vec<(u32, Labels)> = self
            .series
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, l)| (i as u32, l))
            .collect();
        let samples: Vec<(u32, i64, u64)> = self
            .head
            .iter()
            .flat_map(|(&id, m)| m.iter().map(move |(&t, &v)| (id, t, v)))
            .collect();
        self.disk.wal = if series.is_empty() {
            vec![]
        } else {
            encode_record(&Record::Write { series, samples })
        };
    }
    fn build_block(
        &mut self,
        data: BTreeMap<u32, BTreeMap<i64, u64>>,
        parents: Vec<u64>,
    ) -> Option<Block> {
        let data: BTreeMap<_, _> = data.into_iter().filter(|(_, m)| !m.is_empty()).collect();
        let mint = data
            .values()
            .filter_map(|m| m.keys().next())
            .min()
            .copied()?;
        let maxt = data
            .values()
            .filter_map(|m| m.keys().next_back())
            .max()
            .copied()?;
        let chunks = data
            .iter()
            .map(|(&id, m)| {
                (
                    id,
                    encode_chunk(&m.iter().map(|(&t, &v)| (t, v)).collect::<Vec<_>>()),
                )
            })
            .collect();
        let id = self.disk.next_block;
        self.disk.next_block += 1;
        Some(Block {
            id,
            mint,
            maxt,
            parents,
            chunks,
            tombstones: vec![],
        })
    }
    /// Move head samples with ts < `upto` into a new immutable block.
    pub(crate) fn flush(&mut self, upto: i64) -> Result<(), EngineError> {
        let mut taken: BTreeMap<u32, BTreeMap<i64, u64>> = BTreeMap::new();
        for (&id, m) in self.head.iter_mut() {
            let tail = m.split_off(&upto);
            taken.insert(id, std::mem::replace(m, tail));
        }
        self.head.retain(|_, m| !m.is_empty());
        if let Some(b) = self.build_block(taken, vec![]) {
            self.disk.blocks.push(b);
            self.stats.flushes += 1;
            if self.fail.take() == Some(Failpoint::AfterFlushBlock) {
                return Err(EngineError::Crashed); // block is durable, WAL still holds the same samples
            }
        }
        self.rewrite_wal();
        Ok(())
    }
    /// Vertical compaction of overlapping blocks (and cleanup of blocks with tombstones or data under the floor).
    pub(crate) fn compact(&mut self) -> Result<(), EngineError> {
        let mut order: Vec<usize> = (0..self.disk.blocks.len()).collect();
        order.sort_by_key(|&i| self.disk.blocks[i].mint);
        let mut groups: Vec<Vec<u64>> = vec![];
        let mut cur_max = i64::MIN;
        for i in order {
            let b = &self.disk.blocks[i];
            match groups.last_mut() {
                Some(g) if b.mint <= cur_max => {
                    g.push(b.id);
                    cur_max = cur_max.max(b.maxt);
                }
                _ => {
                    groups.push(vec![b.id]);
                    cur_max = b.maxt;
                }
            }
        }
        for g in groups {
            let blocks: Vec<Block> = {
                let mut v: Vec<Block> = self
                    .disk
                    .blocks
                    .iter()
                    .filter(|b| g.contains(&b.id))
                    .cloned()
                    .collect();
                v.sort_by_key(|b| b.id);
                v
            };
            let dirty = blocks.len() > 1
                || !blocks[0].tombstones.is_empty()
                || blocks[0].mint < self.disk.floor;
            if !dirty {
                continue;
            }
            let mut merged: BTreeMap<u32, BTreeMap<i64, u64>> = BTreeMap::new();
            for b in &blocks {
                for &sid in b.chunks.keys() {
                    let m = merged.entry(sid).or_default();
                    m.extend(
                        b.series_points(sid)
                            .into_iter()
                            .filter(|&(t, _)| t >= self.disk.floor),
                    );
                }
            }
            let parents: Vec<u64> = blocks.iter().map(|b| b.id).collect();
            if let Some(nb) = self.build_block(merged, parents.clone()) {
                self.disk.blocks.push(nb);
            }
            if self.fail.take() == Some(Failpoint::AfterNewBlock) {
                return Err(EngineError::Crashed); // new block AND parents are on disk
            }
            self.disk.blocks.retain(|b| !parents.contains(&b.id));
            self.stats.compactions += 1;
        }
        self.disk.blocks.sort_by_key(|b| b.id);
        Ok(())
    }
    pub(crate) fn apply_retention(&mut self, cutoff: i64) {
        if cutoff <= self.disk.floor {
            return;
        }
        self.disk.floor = cutoff;
        self.disk.blocks.retain(|b| b.maxt >= cutoff);
        for m in self.head.values_mut() {
            *m = m.split_off(&cutoff);
        }
        self.head.retain(|_, m| !m.is_empty());
    }
    pub(crate) fn delete(&mut self, ms: &[Matcher], mint: i64, maxt: i64) {
        let ids = self.select_ids(ms);
        if ids.is_empty() {
            return;
        }
        for b in self
            .disk
            .blocks
            .iter_mut()
            .filter(|b| b.maxt >= mint && b.mint <= maxt)
        {
            for &id in &ids {
                if b.chunks.contains_key(&id) {
                    b.tombstones.push((id, mint, maxt));
                }
            }
        }
        self.disk
            .wal
            .extend_from_slice(&encode_record(&Record::Delete {
                ids: ids.clone(),
                mint,
                maxt,
            }));
        self.apply_delete_head(&ids, mint, maxt);
    }
    pub(crate) fn apply_delete_head(&mut self, ids: &[u32], mint: i64, maxt: i64) {
        for id in ids {
            if let Some(m) = self.head.get_mut(id) {
                m.retain(|&t, _| t < mint || t > maxt);
            }
        }
        self.head.retain(|_, m| !m.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::Engine;
    use crate::matchers::{Matcher, Op, labels};

    #[test]
    fn compaction_merges_overlapping_blocks_and_newer_data_wins() {
        let mut e = Engine::new(usize::MAX);
        let l = labels("m", &[]);
        e.write(&[(l.clone(), 10, 1.0), (l.clone(), 20, 1.0)])
            .unwrap();
        e.flush(100).unwrap();
        e.write(&[(l.clone(), 15, 2.0), (l.clone(), 20, 2.0)])
            .unwrap();
        e.flush(100).unwrap();
        assert_eq!(
            e.disk.blocks.len(),
            2,
            "the late data made an overlapping block"
        );
        e.compact().unwrap();
        assert_eq!(e.disk.blocks.len(), 1);
        assert_eq!(
            e.disk.blocks[0].parents.len(),
            2,
            "the new block records what it replaced"
        );
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        let vals: Vec<f64> = e.query_raw(&all, 0, 100)[0]
            .1
            .iter()
            .map(|&(_, v)| f64::from_bits(v))
            .collect();
        assert_eq!(vals, [1.0, 2.0, 2.0]);
    }

    #[test]
    fn a_tombstone_hides_block_data_until_compaction_removes_it() {
        let mut e = Engine::new(usize::MAX);
        let l = labels("m", &[]);
        e.write(&[(l.clone(), 1, 1.0), (l.clone(), 2, 2.0)])
            .unwrap();
        e.flush(100).unwrap();
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        e.delete(&all, 2, 2);
        assert_eq!(e.query_raw(&all, 0, 10)[0].1.len(), 1);
        e.compact().unwrap();
        assert!(e.disk.blocks[0].tombstones.is_empty());
        assert_eq!(e.query_raw(&all, 0, 10)[0].1.len(), 1);
    }
}
