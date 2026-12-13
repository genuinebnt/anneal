//! The slotted page: a header, a slot array growing from the front and tuple bytes growing from the back, with the
//! free space in between. A slot is `(offset, len)`, and a deleted slot becomes a tombstone that a later insert reuses,
//! so no other record id ever shifts. `live_bytes` makes free-space accounting exact and O(1). When an insert fits in the
//! total free space but not in the gap, the page compacts itself. A checksum over the page catches torn or rotted pages.

use std::cell::Cell;

pub(crate) const PAGE_SIZE: usize = 512;
pub(crate) const HEADER: usize = 16;
pub(crate) const SLOT: usize = 4;
pub(crate) const MIN_REC: usize = 9; // big enough for the largest pointer record (Overflow)
pub(crate) const INLINE_MAX: usize = 120; // payloads above this go to overflow pages
pub(crate) const OV_CHUNK: usize = PAGE_SIZE - HEADER;
pub(crate) const NONE: u32 = u32::MAX;

pub(crate) const KIND_SLOTTED: u8 = 0;
pub(crate) const KIND_OVERFLOW: u8 = 1;
pub(crate) const KIND_FREE: u8 = 2;

thread_local! {
    /// In-page compactions so far. The old file used one global atomic; a per-thread counter gives the binary the same
    /// numbers and keeps tests that run side by side from counting each other's compactions.
    static COMPACTIONS: Cell<u64> = const { Cell::new(0) };
}

/// How many in-page compactions this thread has done.
pub(crate) fn compactions() -> u64 {
    COMPACTIONS.with(Cell::get)
}

// ---------- the slotted page ----------
#[derive(Clone)]
pub(crate) struct Page {
    pub(crate) b: [u8; PAGE_SIZE],
}

fn fnv32(data: &[u8]) -> u32 {
    data.iter().fold(0x811c_9dc5u32, |h, &x| {
        (h ^ x as u32).wrapping_mul(0x0100_0193)
    })
}

impl Page {
    pub(crate) fn zeroed() -> Page {
        Page { b: [0; PAGE_SIZE] }
    }
    pub(crate) fn new_slotted(id: u32) -> Page {
        let mut p = Page::zeroed();
        p.b[4..8].copy_from_slice(&id.to_le_bytes());
        p.b[8] = KIND_SLOTTED;
        p.set_u16(12, PAGE_SIZE);
        p
    }
    pub(crate) fn new_overflow(id: u32, next: u32, chunk: &[u8]) -> Page {
        let mut p = Page::zeroed();
        p.b[4..8].copy_from_slice(&id.to_le_bytes());
        p.b[8] = KIND_OVERFLOW;
        p.b[10..14].copy_from_slice(&next.to_le_bytes());
        p.set_u16(14, chunk.len());
        p.b[HEADER..HEADER + chunk.len()].copy_from_slice(chunk);
        p
    }
    pub(crate) fn u16_at(&self, o: usize) -> usize {
        u16::from_le_bytes([self.b[o], self.b[o + 1]]) as usize
    }
    fn set_u16(&mut self, o: usize, v: usize) {
        self.b[o..o + 2].copy_from_slice(&(v as u16).to_le_bytes());
    }
    pub(crate) fn kind(&self) -> u8 {
        self.b[8]
    }
    pub(crate) fn nslots(&self) -> usize {
        self.u16_at(10)
    }
    fn free_end(&self) -> usize {
        self.u16_at(12)
    }
    pub(crate) fn live(&self) -> usize {
        self.u16_at(14)
    }
    fn slot(&self, i: usize) -> (usize, usize) {
        let o = HEADER + i * SLOT;
        (self.u16_at(o), self.u16_at(o + 2))
    }
    fn set_slot(&mut self, i: usize, off: usize, len: usize) {
        let o = HEADER + i * SLOT;
        self.set_u16(o, off);
        self.set_u16(o + 2, len);
    }
    /// Gap between the end of the slot array and the start of tuple data.
    pub(crate) fn contiguous_free(&self) -> usize {
        self.free_end() - (HEADER + self.nslots() * SLOT)
    }
    /// All reclaimable bytes, gap plus holes left by deletes and shrinking updates.
    pub(crate) fn total_free(&self) -> usize {
        PAGE_SIZE - HEADER - self.nslots() * SLOT - self.live()
    }
    pub(crate) fn get(&self, slot: usize) -> Option<&[u8]> {
        if slot >= self.nslots() {
            return None;
        }
        let (off, len) = self.slot(slot);
        (off != 0).then(|| &self.b[off..off + len])
    }
    fn place(&mut self, slot: usize, rec: &[u8]) {
        let off = self.free_end() - rec.len();
        self.b[off..off + rec.len()].copy_from_slice(rec);
        self.set_u16(12, off);
        self.set_slot(slot, off, rec.len());
        self.set_u16(14, self.live() + rec.len());
    }
    /// Insert, reusing a tombstone slot if there is one. Compacts when only the holes make it fit.
    pub(crate) fn insert(&mut self, rec: &[u8]) -> Option<usize> {
        let n = self.nslots();
        let reuse = (0..n).find(|&i| self.slot(i).0 == 0);
        let need = rec.len() + if reuse.is_some() { 0 } else { SLOT };
        if need > self.total_free() {
            return None;
        }
        if need > self.contiguous_free() {
            self.compact();
        }
        let slot = reuse.unwrap_or_else(|| {
            self.set_u16(10, n + 1);
            n
        });
        self.place(slot, rec);
        Some(slot)
    }
    pub(crate) fn delete(&mut self, slot: usize) {
        let (off, len) = self.slot(slot);
        assert!(off != 0, "double delete");
        self.set_slot(slot, 0, 0);
        self.set_u16(14, self.live() - len);
        // Trailing tombstones can be dropped: no rid beyond them exists.
        while self.nslots() > 0 && self.slot(self.nslots() - 1).0 == 0 {
            self.set_u16(10, self.nslots() - 1);
        }
    }
    /// Overwrite a tuple. Shrinking happens in place; growing needs enough total free space (after compaction).
    pub(crate) fn update(&mut self, slot: usize, rec: &[u8]) -> bool {
        let (off, len) = self.slot(slot);
        assert!(off != 0);
        if rec.len() <= len {
            self.b[off..off + rec.len()].copy_from_slice(rec);
            self.set_slot(slot, off, rec.len());
            self.set_u16(14, self.live() - (len - rec.len()));
            return true;
        }
        if rec.len() > self.total_free() + len {
            return false;
        }
        self.set_slot(slot, 0, 0); // detach so compaction skips it; the slot id is kept
        self.set_u16(14, self.live() - len);
        if rec.len() > self.contiguous_free() {
            self.compact();
        }
        self.place(slot, rec);
        true
    }
    /// Slide every live tuple to the back of the page. Slot ids (hence rids) are untouched.
    fn compact(&mut self) {
        COMPACTIONS.with(|c| c.set(c.get() + 1));
        let tuples: Vec<(usize, Vec<u8>)> = (0..self.nslots())
            .filter_map(|i| self.get(i).map(|t| (i, t.to_vec())))
            .collect();
        self.set_u16(12, PAGE_SIZE);
        self.set_u16(14, 0);
        for (i, t) in tuples {
            self.place(i, &t);
        }
    }
    pub(crate) fn seal(&mut self) {
        let c = fnv32(&self.b[4..]);
        self.b[0..4].copy_from_slice(&c.to_le_bytes());
    }
    pub(crate) fn verify(&self) -> bool {
        u32::from_le_bytes([self.b[0], self.b[1], self.b[2], self.b[3]]) == fnv32(&self.b[4..])
    }
    /// Structural invariants of a slotted page.
    pub(crate) fn check(&self) -> Result<(), String> {
        let slots_end = HEADER + self.nslots() * SLOT;
        if slots_end > self.free_end() || self.free_end() > PAGE_SIZE {
            return Err("slot array overlaps data area".into());
        }
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut live = 0;
        for i in 0..self.nslots() {
            let (off, len) = self.slot(i);
            if off == 0 {
                continue;
            }
            if off < self.free_end() || off + len > PAGE_SIZE || len < MIN_REC {
                return Err(format!("slot {i} out of bounds ({off},{len})"));
            }
            spans.push((off, len));
            live += len;
        }
        spans.sort();
        if spans.windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) {
            return Err("tuples overlap".into());
        }
        if live != self.live() {
            return Err(format!("live_bytes {} != recomputed {live}", self.live()));
        }
        if self.total_free() != PAGE_SIZE - slots_end - live {
            return Err("free-space accounting off".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delete_leaves_a_tombstone_that_the_next_insert_reuses() {
        let mut p = Page::new_slotted(0);
        let a = p.insert(&[1; 20]).unwrap();
        let b = p.insert(&[2; 20]).unwrap();
        let c = p.insert(&[3; 20]).unwrap();
        p.delete(b);
        assert_eq!(
            (p.nslots(), p.get(b)),
            (3, None),
            "slot b is a tombstone, c keeps its id"
        );
        assert_eq!(p.insert(&[4; 20]), Some(b));
        assert_eq!(
            (p.get(a), p.get(c)),
            (Some(&[1u8; 20][..]), Some(&[3u8; 20][..]))
        );
        p.check().unwrap();
    }

    #[test]
    fn trailing_tombstones_are_dropped_from_the_slot_array() {
        let mut p = Page::new_slotted(0);
        let a = p.insert(&[1; 20]).unwrap();
        let b = p.insert(&[2; 20]).unwrap();
        p.delete(b);
        assert_eq!(p.nslots(), 1);
        p.delete(a);
        assert_eq!((p.nslots(), p.total_free()), (0, PAGE_SIZE - HEADER));
    }

    #[test]
    fn shrinking_in_place_returns_the_bytes_to_free_space() {
        let mut p = Page::new_slotted(0);
        let s = p.insert(&[5; 100]).unwrap();
        let before = p.total_free();
        assert!(p.update(s, &[6; 40]));
        assert_eq!(p.total_free(), before + 60);
        assert_eq!(p.get(s), Some(&[6u8; 40][..]));
        p.check().unwrap();
    }

    #[test]
    fn the_checksum_covers_the_header_too() {
        let mut p = Page::new_slotted(3);
        p.insert(&[9; 30]).unwrap();
        p.seal();
        assert!(p.verify());
        p.b[10] ^= 1; // nslots
        assert!(!p.verify());
    }
}
