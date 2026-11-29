//! APPEND-ONLY: every version of a key in one chain. Oldest-to-newest (O2N) makes adding cheap and current reads walk
//! the whole chain; newest-to-oldest (N2O, PostgreSQL's order for current reads) makes old snapshots walk far.

use std::collections::VecDeque;

use crate::Row;
use crate::storage::{DeadFn, FixFn, Lookup, Storage, VER_BYTES, Ver, VisFn, fix_ver, scan_chain};
use crate::visibility::Stamp;

/// All versions of a key in one deque. `newest_first` decides the direction; lookups always scan front to back.
pub(super) struct Chain {
    pub(super) newest_first: bool,
    pub(super) chains: Vec<VecDeque<Ver>>,
}

impl Chain {
    fn newest_idx(&self, k: usize) -> usize {
        if self.newest_first {
            0
        } else {
            self.chains[k].len() - 1
        }
    }
}

impl Storage for Chain {
    fn name(&self) -> &'static str {
        if self.newest_first {
            "append N2O"
        } else {
            "append O2N"
        }
    }
    fn load(&mut self, k: usize, row: Row) {
        while self.chains.len() <= k {
            self.chains.push(VecDeque::new());
        }
        self.chains[k].push_back(Ver {
            begin: Stamp::Ts(0),
            end: Stamp::Inf,
            row,
        });
    }
    fn lookup(&mut self, k: usize, vis: VisFn) -> Lookup {
        scan_chain(self.chains[k].iter(), vis)
    }
    fn newest(&self, k: usize) -> (Stamp, Row) {
        let v = &self.chains[k][self.newest_idx(k)];
        (v.begin, v.row)
    }
    fn install(&mut self, k: usize, row: Row, by: usize) {
        let i = self.newest_idx(k);
        self.chains[k][i].end = Stamp::Tx(by);
        let v = Ver {
            begin: Stamp::Tx(by),
            end: Stamp::Inf,
            row,
        };
        if self.newest_first {
            self.chains[k].push_front(v)
        } else {
            self.chains[k].push_back(v)
        }
    }
    fn overwrite_newest(&mut self, k: usize, row: Row) {
        let i = self.newest_idx(k);
        self.chains[k][i].row = row;
    }
    fn rollback(&mut self, k: usize) {
        if self.newest_first {
            self.chains[k].pop_front()
        } else {
            self.chains[k].pop_back()
        };
        let i = self.newest_idx(k);
        self.chains[k][i].end = Stamp::Inf;
    }
    fn clean_key(&mut self, k: usize, dead: DeadFn, fix: FixFn) -> (usize, usize) {
        let before = self.chains[k].len();
        self.chains[k].retain(|v| v.end == Stamp::Inf || !dead(v.end));
        self.chains[k].iter_mut().for_each(|v| fix_ver(v, fix));
        (before, before - self.chains[k].len())
    }
    fn bytes(&self) -> usize {
        self.versions() * VER_BYTES
    }
    fn versions(&self) -> usize {
        self.chains.iter().map(|c| c.len()).sum()
    }
}
