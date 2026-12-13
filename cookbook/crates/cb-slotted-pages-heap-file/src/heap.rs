//! The heap file: the pages of a table plus a page directory of free bytes per page, so an insert finds room without
//! any IO. The other placements are here to be measured: walking a linked list of pages, and append-only. Updates stay
//! in place when they fit; otherwise the data moves and a forward pointer keeps the rid. Values over 120 bytes go to
//! overflow pages, which are recycled when freed.

use crate::page::{HEADER, INLINE_MAX, KIND_FREE, KIND_SLOTTED, NONE, OV_CHUNK, Page, SLOT};
use crate::record::{Rec, Rid, decode, enc_data, enc_forward, enc_overflow};
use crate::store::PageStore;

#[derive(Debug)]
pub(crate) enum HeapError {
    Corrupt(u32),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Placement {
    /// Free-space map in memory: pick the first page with room, no IO.
    Directory,
    /// Walk the page chain reading each page until one has room.
    LinkedList,
    /// Only the last page is considered: never reuses space freed earlier.
    AppendOnly,
}

#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) kind: u8,
    pub(crate) free: usize,
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Stats {
    pub(crate) in_place: u64,
    pub(crate) forwarded: u64,
    pub(crate) overflow_values: u64,
    pub(crate) collapsed: u64,
}

pub(crate) struct HeapFile<D: PageStore> {
    pub(crate) disk: D,
    pub(crate) dir: Vec<Entry>,
    pub(crate) free_pages: Vec<u32>,
    placement: Placement,
    pub(crate) stats: Stats,
}

type R<T> = Result<T, HeapError>;

impl<D: PageStore> HeapFile<D> {
    pub(crate) fn new(disk: D, placement: Placement) -> Self {
        HeapFile {
            disk,
            dir: Vec::new(),
            free_pages: Vec::new(),
            placement,
            stats: Stats::default(),
        }
    }
    pub(crate) fn load(&mut self, id: u32) -> R<Page> {
        let p = self.disk.read(id);
        if p.verify() {
            Ok(p)
        } else {
            Err(HeapError::Corrupt(id))
        }
    }
    fn store(&mut self, id: u32, p: &mut Page) {
        p.seal();
        self.disk.write(id, p);
        self.dir[id as usize] = Entry {
            kind: p.kind(),
            free: if p.kind() == KIND_SLOTTED {
                p.total_free()
            } else {
                0
            },
        };
    }
    /// A raw page for the slotted or overflow role: reuse a freed overflow page before growing the file.
    fn alloc_page(&mut self) -> u32 {
        if let Some(id) = self.free_pages.pop() {
            return id;
        }
        let id = self.disk.allocate();
        self.dir.push(Entry {
            kind: KIND_FREE,
            free: 0,
        });
        id
    }
    fn new_slotted_page(&mut self) -> u32 {
        let id = self.alloc_page();
        let mut p = Page::new_slotted(id);
        self.store(id, &mut p);
        id
    }
    fn find_page(&mut self, need: usize) -> R<Option<u32>> {
        match self.placement {
            Placement::Directory => Ok(self
                .dir
                .iter()
                .position(|e| e.kind == KIND_SLOTTED && e.free >= need)
                .map(|i| i as u32)),
            Placement::LinkedList => {
                for id in 0..self.dir.len() as u32 {
                    if self.dir[id as usize].kind == KIND_SLOTTED
                        && self.load(id)?.total_free() >= need
                    {
                        return Ok(Some(id));
                    }
                }
                Ok(None)
            }
            Placement::AppendOnly => {
                let last = (0..self.dir.len())
                    .rev()
                    .find(|&i| self.dir[i].kind == KIND_SLOTTED);
                Ok(last.filter(|&i| self.dir[i].free >= need).map(|i| i as u32))
            }
        }
    }
    fn place(&mut self, rec: &[u8]) -> R<Rid> {
        let need = rec.len() + SLOT;
        let id = match self.find_page(need)? {
            Some(id) => id,
            None => self.new_slotted_page(),
        };
        let mut p = self.load(id)?;
        let slot = p.insert(rec).expect("directory promised room");
        self.store(id, &mut p);
        Ok(Rid {
            page: id,
            slot: slot as u16,
        })
    }
    /// Large values live in a chain of overflow pages; the home record keeps just (len, first page).
    fn write_chain(&mut self, data: &[u8]) -> u32 {
        let mut next = NONE;
        for chunk in data.chunks(OV_CHUNK).rev() {
            let id = self.alloc_page();
            let mut p = Page::new_overflow(id, next, chunk);
            self.store(id, &mut p);
            next = id;
        }
        next
    }
    fn read_chain(&mut self, first: u32, len: usize) -> R<Vec<u8>> {
        let (mut out, mut id) = (Vec::with_capacity(len), first);
        while id != NONE {
            let p = self.load(id)?;
            let n = p.u16_at(14);
            out.extend_from_slice(&p.b[HEADER..HEADER + n]);
            id = u32::from_le_bytes([p.b[10], p.b[11], p.b[12], p.b[13]]);
        }
        assert_eq!(out.len(), len);
        Ok(out)
    }
    fn free_chain(&mut self, first: u32) -> R<()> {
        let mut id = first;
        while id != NONE {
            let p = self.load(id)?;
            let next = u32::from_le_bytes([p.b[10], p.b[11], p.b[12], p.b[13]]);
            self.dir[id as usize] = Entry {
                kind: KIND_FREE,
                free: 0,
            };
            self.free_pages.push(id);
            id = next;
        }
        Ok(())
    }
    fn encode_home(&mut self, data: &[u8]) -> Vec<u8> {
        if data.len() <= INLINE_MAX {
            enc_data(0, data)
        } else {
            self.stats.overflow_values += 1;
            let first = self.write_chain(data);
            enc_overflow(data.len(), first)
        }
    }
    pub(crate) fn record_at(&mut self, rid: Rid) -> R<Option<Rec>> {
        let p = self.load(rid.page)?;
        Ok(p.get(rid.slot as usize).map(decode))
    }

    pub(crate) fn insert(&mut self, data: &[u8]) -> R<Rid> {
        let rec = self.encode_home(data);
        self.place(&rec)
    }
    pub(crate) fn read(&mut self, rid: Rid) -> R<Option<Vec<u8>>> {
        match self.record_at(rid)? {
            Some(Rec::Inline(d)) => Ok(Some(d)),
            Some(Rec::Overflow { len, first }) => Ok(Some(self.read_chain(first, len)?)),
            Some(Rec::Forward(t)) => match self.record_at(t)? {
                Some(Rec::Moved(d)) => Ok(Some(d)),
                _ => panic!("forward pointer to a non-moved record"),
            },
            Some(Rec::Moved(_)) | None => Ok(None), // a Moved record is not addressable by users
        }
    }
    fn release_dependents(&mut self, old: Rec) -> R<()> {
        match old {
            Rec::Forward(t) => {
                let mut p = self.load(t.page)?;
                p.delete(t.slot as usize);
                self.store(t.page, &mut p);
            }
            Rec::Overflow { first, .. } => self.free_chain(first)?,
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn delete(&mut self, rid: Rid) -> R<bool> {
        let old = match self.record_at(rid)? {
            Some(Rec::Moved(_)) | None => return Ok(false),
            Some(r) => r,
        };
        let mut p = self.load(rid.page)?;
        p.delete(rid.slot as usize);
        self.store(rid.page, &mut p);
        self.release_dependents(old)?;
        Ok(true)
    }
    /// Replace the value; the rid is stable. In place when it fits (growing may compact), otherwise relocate
    /// the data and leave a forward pointer in the original slot.
    pub(crate) fn update(&mut self, rid: Rid, data: &[u8]) -> R<bool> {
        let old = match self.record_at(rid)? {
            Some(Rec::Moved(_)) | None => return Ok(false),
            Some(r) => r,
        };
        let was_forward = matches!(old, Rec::Forward(_));
        let new_rec = self.encode_home(data);
        let mut p = self.load(rid.page)?;
        if p.update(rid.slot as usize, &new_rec) {
            self.store(rid.page, &mut p);
            self.stats.in_place += 1;
            self.stats.collapsed += was_forward as u64;
        } else {
            let target = self.place(&enc_data(3, data))?;
            let mut p = self.load(rid.page)?; // placement may have rewritten pages
            assert!(
                p.update(rid.slot as usize, &enc_forward(target)),
                "a pointer always fits over a record"
            );
            self.store(rid.page, &mut p);
            self.stats.forwarded += 1;
        }
        self.release_dependents(old)?;
        Ok(true)
    }
    /// Sequential scan through the page directory in page order.
    pub(crate) fn scan(&mut self) -> R<Vec<(Rid, Vec<u8>)>> {
        let mut out = Vec::new();
        for id in 0..self.dir.len() as u32 {
            if self.dir[id as usize].kind != KIND_SLOTTED {
                continue;
            }
            let p = self.load(id)?;
            for s in 0..p.nslots() {
                let rid = Rid {
                    page: id,
                    slot: s as u16,
                };
                if let Some(Rec::Moved(_)) = p.get(s).map(decode) {
                    continue; // reached through its forward pointer instead
                }
                if let Some(d) = self.read(rid)? {
                    out.push((rid, d));
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SimDisk;

    #[test]
    fn a_deleted_rid_reads_as_none_and_cannot_be_deleted_twice() {
        let mut h = HeapFile::new(SimDisk::default(), Placement::Directory);
        let r = h.insert(b"hello").unwrap();
        assert!(h.delete(r).unwrap());
        assert_eq!(h.read(r).unwrap(), None);
        assert!(!h.delete(r).unwrap());
        assert!(!h.update(r, b"x").unwrap());
    }

    #[test]
    fn the_directory_finds_room_without_reading_a_page() {
        let mut h = HeapFile::new(SimDisk::default(), Placement::Directory);
        h.insert(&[1; 30]).unwrap();
        let (reads, _) = h.disk.io();
        h.insert(&[2; 30]).unwrap();
        assert_eq!(
            h.disk.io().0,
            reads + 1,
            "one read: the page that gets the tuple"
        );
    }

    #[test]
    fn a_value_over_the_inline_limit_goes_to_overflow_pages() {
        let mut h = HeapFile::new(SimDisk::default(), Placement::Directory);
        let big = vec![7u8; INLINE_MAX + 1];
        let r = h.insert(&big).unwrap();
        assert_eq!(h.stats.overflow_values, 1);
        assert_eq!(h.read(r).unwrap(), Some(big));
    }
}
