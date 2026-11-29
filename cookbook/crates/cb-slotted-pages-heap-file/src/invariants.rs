//! The heap file's invariants, checked after every operation of the model test: each page's structure and its
//! directory entry, forward pointers paired with Moved records, every overflow page reachable exactly once. And `space`,
//! which measures utilisation and holes for the tables.

use std::collections::HashSet;

use crate::heap::HeapFile;
use crate::page::{KIND_FREE, KIND_OVERFLOW, KIND_SLOTTED, NONE, PAGE_SIZE};
use crate::record::{Rec, decode};
use crate::store::PageStore;

impl<D: PageStore> HeapFile<D> {
    pub(crate) fn check_page(&mut self, id: u32) {
        let e = self.dir[id as usize];
        if e.kind != KIND_SLOTTED {
            return;
        }
        let p = self.load(id).expect("checksum");
        p.check().unwrap_or_else(|m| panic!("page {id}: {m}"));
        assert_eq!(
            e.free,
            p.total_free(),
            "directory out of sync with page {id}"
        );
    }
    pub(crate) fn check_all(&mut self) {
        assert_eq!(self.dir.len() as u32, self.disk.pages());
        let (mut forwards, mut moved) = (HashSet::new(), 0);
        let mut chain_pages = HashSet::new();
        for id in 0..self.dir.len() as u32 {
            self.check_page(id);
            if self.dir[id as usize].kind != KIND_SLOTTED {
                continue;
            }
            let p = self.load(id).unwrap();
            for s in 0..p.nslots() {
                match p.get(s).map(decode) {
                    Some(Rec::Forward(t)) => {
                        assert!(forwards.insert(t), "two forwards to one target")
                    }
                    Some(Rec::Moved(_)) => moved += 1,
                    Some(Rec::Overflow { len, first }) => {
                        let (mut n, mut pid) = (0, first);
                        while pid != NONE {
                            assert!(chain_pages.insert(pid), "overflow page shared");
                            let q = self.load(pid).unwrap();
                            assert_eq!(q.kind(), KIND_OVERFLOW);
                            n += q.u16_at(14);
                            pid = u32::from_le_bytes([q.b[10], q.b[11], q.b[12], q.b[13]]);
                        }
                        assert_eq!(n, len);
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(
            forwards.len(),
            moved,
            "forward pointers and moved records must pair up"
        );
        for t in &forwards {
            assert!(matches!(self.record_at(*t).unwrap(), Some(Rec::Moved(_))));
        }
        let overflow_pages: HashSet<u32> = (0..self.dir.len() as u32)
            .filter(|&i| self.dir[i as usize].kind == KIND_OVERFLOW)
            .collect();
        assert_eq!(
            overflow_pages, chain_pages,
            "leaked or dangling overflow pages"
        );
        let free: HashSet<u32> = self.free_pages.iter().copied().collect();
        assert!(free.iter().all(|&i| self.dir[i as usize].kind == KIND_FREE));
    }
    /// (slotted pages, overflow pages, payload bytes, hole bytes, total file bytes)
    pub(crate) fn space(&mut self) -> (usize, usize, usize, usize, usize) {
        let (mut slotted, mut ov, mut payload, mut holes) = (0, 0, 0, 0);
        for id in 0..self.dir.len() as u32 {
            match self.dir[id as usize].kind {
                KIND_SLOTTED => {
                    let p = self.load(id).unwrap();
                    slotted += 1;
                    payload += p.live();
                    holes += p.total_free() - p.contiguous_free();
                }
                KIND_OVERFLOW => {
                    ov += 1;
                    payload += self.load(id).unwrap().u16_at(14);
                }
                _ => {}
            }
        }
        (slotted, ov, payload, holes, self.dir.len() * PAGE_SIZE)
    }
}
