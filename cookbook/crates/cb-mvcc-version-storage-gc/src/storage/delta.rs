//! DELTA: the main table keeps the newest full row, and older versions are UNDO RECORDS holding only the changed
//! columns (Oracle undo, the MySQL rollback segment). A reader applies them backwards to rebuild an old row. Least
//! space, costliest old reads.

use crate::storage::{
    DELTA_BASE, DELTA_COL, DeadFn, FixFn, Lookup, Storage, VER_BYTES, Ver, VisFn, fix_ver,
};
use crate::visibility::{Stamp, Vis};
use crate::{COLS, Row};

/// Undo record: the OLD value of every column the update changed, and the stamps of the version it reconstructs.
pub(super) struct Delta {
    begin: Stamp,
    end: Stamp,
    cols: Vec<(usize, i64)>,
}

pub(super) struct DeltaStore {
    pub(super) main: Vec<Ver>,
    pub(super) deltas: Vec<Vec<Delta>>, // oldest first; reconstruction walks from the back applying undo
}

impl Storage for DeltaStore {
    fn name(&self) -> &'static str {
        "delta"
    }
    fn load(&mut self, k: usize, row: Row) {
        while self.main.len() <= k {
            self.main.push(Ver {
                begin: Stamp::Ts(0),
                end: Stamp::Inf,
                row: [0; COLS],
            });
            self.deltas.push(Vec::new());
        }
        self.main[k].row = row;
    }
    fn lookup(&mut self, k: usize, vis: VisFn) -> Lookup {
        let mut l = Lookup {
            row: None,
            end: Stamp::Inf,
            conflict: false,
            steps: 1,
        };
        let m = &self.main[k];
        match vis(m.begin, m.end) {
            Vis::Yes => {
                l.row = Some(m.row);
                return l;
            }
            Vis::Conflict => {
                l.conflict = true;
                return l;
            }
            Vis::No => {}
        }
        let mut row = m.row;
        for d in self.deltas[k].iter().rev() {
            l.steps += 1;
            d.cols.iter().for_each(|&(c, v)| row[c] = v); // apply the undo record backwards
            match vis(d.begin, d.end) {
                Vis::Yes => {
                    l.row = Some(row);
                    l.end = d.end;
                    return l;
                }
                Vis::Conflict => {
                    l.conflict = true;
                    return l;
                }
                Vis::No => {}
            }
        }
        l
    }
    fn newest(&self, k: usize) -> (Stamp, Row) {
        (self.main[k].begin, self.main[k].row)
    }
    fn install(&mut self, k: usize, row: Row, by: usize) {
        let old = &self.main[k];
        let cols = (0..COLS)
            .filter(|&c| old.row[c] != row[c])
            .map(|c| (c, old.row[c]))
            .collect();
        self.deltas[k].push(Delta {
            begin: old.begin,
            end: Stamp::Tx(by),
            cols,
        });
        self.main[k] = Ver {
            begin: Stamp::Tx(by),
            end: Stamp::Inf,
            row,
        };
    }
    fn overwrite_newest(&mut self, k: usize, row: Row) {
        // keep the undo record complete when the same transaction changes more columns
        let cur = self.main[k].row;
        let d = self.deltas[k]
            .last_mut()
            .expect("own version has an undo record");
        for c in 0..COLS {
            if cur[c] != row[c] && !d.cols.iter().any(|&(cc, _)| cc == c) {
                d.cols.push((c, cur[c]));
            }
        }
        self.main[k].row = row;
    }
    fn rollback(&mut self, k: usize) {
        let d = self.deltas[k].pop().expect("undo record");
        d.cols.iter().for_each(|&(c, v)| self.main[k].row[c] = v);
        self.main[k].begin = d.begin;
        self.main[k].end = Stamp::Inf;
    }
    fn clean_key(&mut self, k: usize, dead: DeadFn, fix: FixFn) -> (usize, usize) {
        let before = self.deltas[k].len();
        // dead undo records form a prefix (ends grow along the chain), and the prefix is all reconstruction can lose
        let n = self.deltas[k]
            .iter()
            .take_while(|d| d.end != Stamp::Inf && dead(d.end))
            .count();
        self.deltas[k].drain(..n);
        for d in &mut self.deltas[k] {
            d.begin = fix(d.begin);
            d.end = fix(d.end);
        }
        fix_ver(&mut self.main[k], fix);
        (before + 1, n)
    }
    fn bytes(&self) -> usize {
        self.main.len() * VER_BYTES
            + self
                .deltas
                .iter()
                .flatten()
                .map(|d| DELTA_BASE + DELTA_COL * d.cols.len())
                .sum::<usize>()
    }
    fn versions(&self) -> usize {
        self.main.len() + self.deltas.iter().map(|d| d.len()).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_undo_record_keeps_only_the_changed_columns() {
        let mut st = DeltaStore {
            main: vec![],
            deltas: vec![],
        };
        st.load(0, [1; COLS]);
        let mut new = [1; COLS];
        new[4] = 9;
        st.install(0, new, 3);
        assert_eq!(st.deltas[0][0].cols, vec![(4, 1)]);
        new[6] = 8;
        st.overwrite_newest(0, new);
        assert_eq!(
            st.deltas[0][0].cols,
            vec![(4, 1), (6, 1)],
            "the same writer changed one more column"
        );
        assert!(
            st.bytes() < 2 * VER_BYTES,
            "an undo record is smaller than a full version"
        );
    }
}
