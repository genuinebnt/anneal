//! Garbage collection. A version is dead when its `end` committed at or before the WATERMARK, the oldest active
//! snapshot. Cooperative GC cleans the keys a reader walks; vacuum scans every key; epoch GC cleans the keys a commit
//! superseded once the watermark passes it. In paranoid mode every pass is checked: no active transaction's reads may
//! change. [`Eng::finish`] aborts everything, vacuums with nobody active and checks the final state.

use std::collections::{BTreeMap, BTreeSet};

use crate::engine::Eng;
use crate::visibility::{Stamp, TxState, resolve, visible};
use crate::{Row, Ts};

impl Eng {
    pub(super) fn epoch_collect(&mut self) {
        let wm = self.watermark();
        let mut keys = BTreeSet::new();
        while self.epoch_q.front().is_some_and(|(ts, _)| *ts <= wm) {
            keys.extend(self.epoch_q.pop_front().unwrap().1);
        }
        let keys: Vec<usize> = keys.into_iter().collect();
        self.collect(&keys);
    }

    /// Reads of every active transaction on every key, without side effects on rts or statistics.
    fn peek_all(&mut self) -> Vec<(bool, Option<Row>)> {
        let mut out = Vec::new();
        let actives: Vec<(usize, Ts)> = self
            .slots
            .iter()
            .flatten()
            .map(|t| (t.id, t.snap))
            .collect();
        for (id, snap) in actives {
            for k in 0..self.rts.len() {
                let tt = &self.tt;
                let l = self
                    .store
                    .lookup(k, &mut |b, e| visible(tt, id, snap, b, e));
                out.push((l.conflict, l.row));
            }
        }
        out
    }

    /// Removes the dead versions of `keys` (in paranoid mode, checking that no active reader is affected).
    pub(crate) fn collect(&mut self, keys: &[usize]) {
        let before = if self.paranoid {
            Some(self.peek_all())
        } else {
            None
        };
        let wm = self.watermark();
        let tt = &self.tt;
        let dead =
            |end: Stamp| matches!(resolve(tt, end), Some((e, TxState::Committed)) if e <= wm);
        let fix = |s: Stamp| match s {
            Stamp::Tx(id) => match tt.get(&id) {
                Some(e) if e.state == TxState::Committed => Stamp::Ts(e.ts),
                _ => s,
            },
            _ => s,
        };
        for &k in keys {
            let (ex, rm) = self.store.clean_key(k, &dead, &fix);
            self.st.gc_examined += ex as u64;
            self.st.gc_removed += rm as u64;
        }
        if let Some(b) = before {
            assert_eq!(
                b,
                self.peek_all(),
                "GC changed what an active transaction sees ({:?})",
                self.store.name()
            );
        }
    }

    /// Abort everything, vacuum with nobody active, and verify the final state against the oracle and the secondary index.
    pub fn finish(&mut self) {
        for s in 0..self.slots.len() {
            if self.slots[s].is_some() {
                self.abort(s);
            }
        }
        let keys = self.rts.len();
        let all: Vec<usize> = (0..keys).collect();
        self.collect(&all);
        assert_eq!(
            self.store.versions(),
            keys,
            "with no active transaction exactly the newest version of each key remains ({})",
            self.store.name()
        );
        self.begin(0);
        let mut by_value: BTreeMap<i64, BTreeSet<usize>> = BTreeMap::new();
        for k in 0..keys {
            let r = self.read(0, k).expect("no conflicts left");
            by_value.entry(r[0]).or_default().insert(k);
        }
        // logical-pointer secondary index: candidates from the index, then visibility + predicate re-check through the primary key
        for (&v, cands) in &self.sec.clone() {
            let found: BTreeSet<usize> = cands
                .iter()
                .copied()
                .filter(|&k| self.read(0, k).unwrap()[0] == v)
                .collect();
            assert_eq!(
                &found,
                by_value.get(&v).unwrap_or(&BTreeSet::new()),
                "secondary index lookup for value {v}"
            );
        }
        self.slots[0] = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{Cc, Eng, Gc};
    use crate::storage::SCHEMES;

    #[test]
    fn with_nobody_active_gc_leaves_one_version_per_key() {
        for s in SCHEMES {
            let mut e = Eng::new(Cc::MvoccLite, Gc::Off, s, 3, 2, true);
            for v in 1..=4 {
                e.begin(1);
                for k in 0..3 {
                    e.write(1, k, 2, v).unwrap();
                }
                e.commit(1).unwrap();
            }
            assert_eq!(e.store.versions(), 15);
            e.collect(&[0, 1, 2]);
            assert_eq!(e.store.versions(), 3, "{}", e.store.name());
        }
    }

    #[test]
    fn a_long_reader_pins_its_versions() {
        let mut e = Eng::new(Cc::MvoccLite, Gc::Off, SCHEMES[0], 1, 2, true);
        e.begin(0);
        for v in 1..=3 {
            e.begin(1);
            e.write(1, 0, 2, v).unwrap();
            e.commit(1).unwrap();
        }
        e.collect(&[0]);
        assert_eq!(
            e.read(0, 0).unwrap()[2],
            0,
            "snapshot 0 still reads the first row"
        );
    }
}
