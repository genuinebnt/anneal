//! A page of eight sectors. The disk guarantees that one sector is written whole or not at all, and nothing more.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Set(u64),
    /// Not idempotent: replaying it on a page that already has it, or on a damaged page, gives a wrong total.
    Add(u64),
}

pub const SECTORS: usize = 8;
pub const SLOTS: usize = SECTORS - 1;
/// What one page costs in the log and on the disk in a real system (Postgres' 8 KiB), for the byte counts the demo reports.
pub const PAGE_BYTES: u64 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page(pub [u64; SECTORS]);

fn sum(data: &[u64], lsn: u32) -> u32 {
    let mut h = 0xcbf29ce484222325u64 ^ lsn as u64;
    for &w in data {
        for b in w.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    (h ^ (h >> 32)) as u32
}

impl Page {
    pub fn zero() -> Page {
        let mut p = Page([0; SECTORS]);
        p.seal(0);
        p
    }
    /// The LSN of the last log record applied to this page. Redo skips any record at or below it.
    pub fn lsn(&self) -> u32 {
        self.0[0] as u32
    }
    /// The checksum is in the same sector as the LSN, so the pair is written atomically, and it covers the seven data sectors.
    pub fn ok(&self) -> bool {
        (self.0[0] >> 32) as u32 == sum(&self.0[1..], self.lsn())
    }
    pub fn seal(&mut self, lsn: u32) {
        self.0[0] = (sum(&self.0[1..], lsn) as u64) << 32 | lsn as u64;
    }
    pub fn slot(&self, i: usize) -> u64 {
        self.0[1 + i]
    }
    pub fn apply(&mut self, slot: usize, op: Op) {
        let s = &mut self.0[1 + slot];
        *s = match op {
            Op::Set(v) => v,
            Op::Add(d) => s.wrapping_add(d),
        };
    }
    /// What a disk holds after a crash in the middle of writing `new` over `old`: sector i is new if bit i of `mask` is set.
    pub fn torn(old: &Page, new: &Page, mask: u8) -> Page {
        let mut p = *old;
        for i in 0..SECTORS {
            if mask >> i & 1 == 1 {
                p.0[i] = new.0[i];
            }
        }
        p
    }
}
