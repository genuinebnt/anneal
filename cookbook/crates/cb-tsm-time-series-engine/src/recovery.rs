//! Crash recovery: replay the valid WAL prefix (and cut off a torn tail), finish an interrupted compaction by dropping
//! every block that is a parent of another, then re-apply the retention floor to the head.

use std::collections::BTreeSet;

use crate::disk::{Disk, Record, scan_wal};
use crate::engine::Engine;

impl Engine {
    // ---- crash recovery
    pub(crate) fn into_disk(self) -> Disk {
        self.disk
    }
    pub(crate) fn recover(mut disk: Disk, max_series: usize) -> Engine {
        let (records, valid) = scan_wal(&disk.wal);
        disk.wal.truncate(valid); // a torn tail must go, or new appends would sit behind garbage
        let parents: BTreeSet<u64> = disk
            .blocks
            .iter()
            .flat_map(|b| b.parents.iter().copied())
            .collect();
        disk.blocks.retain(|b| !parents.contains(&b.id)); // finish an interrupted compaction
        let mut e = Engine::from_parts(disk, max_series);
        for r in records {
            match r {
                Record::Write { series, samples } => {
                    for (id, l) in series {
                        assert_eq!(
                            id as usize,
                            e.series.len(),
                            "series ids are dense and replayed in order"
                        );
                        e.register(&l);
                    }
                    for (id, t, bits) in samples {
                        e.head_insert(id, t, bits);
                    }
                }
                Record::Delete { ids, mint, maxt } => e.apply_delete_head(&ids, mint, maxt),
            }
        }
        let floor = e.disk.floor;
        for m in e.head.values_mut() {
            *m = m.split_off(&floor);
        }
        e.head.retain(|_, m| !m.is_empty());
        e.stats.ooo_writes = 0;
        e
    }
}

#[cfg(test)]
mod tests {
    use crate::disk::{EngineError, Failpoint};
    use crate::engine::Engine;
    use crate::matchers::{Matcher, Op, labels};

    #[test]
    fn a_torn_write_is_lost_and_everything_acknowledged_survives() {
        let mut e = Engine::new(usize::MAX);
        let l = labels("m", &[]);
        e.write(&[(l.clone(), 1, 1.0)]).unwrap();
        e.fail = Some(Failpoint::TornWal(7));
        assert_eq!(e.write(&[(l.clone(), 2, 2.0)]), Err(EngineError::Crashed));
        let mut e = Engine::recover(e.into_disk(), usize::MAX);
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        assert_eq!(e.query_raw(&all, 0, 10)[0].1, [(1, 1.0f64.to_bits())]);
        e.write(&[(l, 3, 3.0)]).unwrap();
        let e = Engine::recover(e.into_disk(), usize::MAX);
        assert_eq!(
            e.series.len(),
            1,
            "the WAL tail was cut, so the new record replays"
        );
    }

    #[test]
    fn recovery_finishes_an_interrupted_compaction() {
        let mut e = Engine::new(usize::MAX);
        let l = labels("m", &[]);
        e.write(&[(l.clone(), 10, 1.0)]).unwrap();
        e.flush(100).unwrap();
        e.write(&[(l, 10, 2.0)]).unwrap();
        e.flush(100).unwrap();
        e.fail = Some(Failpoint::AfterNewBlock);
        assert_eq!(e.compact(), Err(EngineError::Crashed));
        assert_eq!(
            e.disk.blocks.len(),
            3,
            "the merged block and both parents are on disk"
        );
        let mut e = Engine::recover(e.into_disk(), usize::MAX);
        assert_eq!(e.disk.blocks.len(), 1);
        let all = [Matcher::new("__name__", Op::Eq, "m").unwrap()];
        assert_eq!(e.query_raw(&all, 0, 100)[0].1, [(10, 2.0f64.to_bits())]);
    }
}
