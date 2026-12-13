//! TIME-TRAVEL: the main table keeps the newest full version; older versions are copied to a separate version
//! table.

use crate::storage::{DeadFn, FixFn, Lookup, Storage, VER_BYTES, Ver, VisFn, fix_ver, scan_chain};
use crate::visibility::Stamp;
use crate::{COLS, Row};

/// Newest version in the main table, older ones in a separate version table (oldest first, scanned from the back).
pub(super) struct TimeTravel {
    pub(super) main: Vec<Ver>,
    pub(super) hist: Vec<Vec<Ver>>,
}

impl Storage for TimeTravel {
    fn name(&self) -> &'static str {
        "time-travel"
    }
    fn load(&mut self, k: usize, row: Row) {
        while self.main.len() <= k {
            self.main.push(Ver {
                begin: Stamp::Ts(0),
                end: Stamp::Inf,
                row: [0; COLS],
            });
            self.hist.push(Vec::new());
        }
        self.main[k].row = row;
    }
    fn lookup(&mut self, k: usize, vis: VisFn) -> Lookup {
        scan_chain(
            std::iter::once(&self.main[k]).chain(self.hist[k].iter().rev()),
            vis,
        )
    }
    fn newest(&self, k: usize) -> (Stamp, Row) {
        (self.main[k].begin, self.main[k].row)
    }
    fn install(&mut self, k: usize, row: Row, by: usize) {
        let mut old = self.main[k].clone();
        old.end = Stamp::Tx(by);
        self.hist[k].push(old); // copy the old master to the version table
        self.main[k] = Ver {
            begin: Stamp::Tx(by),
            end: Stamp::Inf,
            row,
        };
    }
    fn overwrite_newest(&mut self, k: usize, row: Row) {
        self.main[k].row = row;
    }
    fn rollback(&mut self, k: usize) {
        let mut old = self.hist[k].pop().expect("predecessor");
        old.end = Stamp::Inf;
        self.main[k] = old;
    }
    fn clean_key(&mut self, k: usize, dead: DeadFn, fix: FixFn) -> (usize, usize) {
        let before = self.hist[k].len();
        self.hist[k].retain(|v| !dead(v.end));
        self.hist[k].iter_mut().for_each(|v| fix_ver(v, fix));
        fix_ver(&mut self.main[k], fix);
        (before + 1, before - self.hist[k].len())
    }
    fn bytes(&self) -> usize {
        self.versions() * VER_BYTES
    }
    fn versions(&self) -> usize {
        self.main.len() + self.hist.iter().map(|h| h.len()).sum::<usize>()
    }
}
