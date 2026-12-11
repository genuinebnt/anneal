//! A page file with an explicit durability barrier. Writes are volatile until `sync`; a crash keeps everything before the
//! last sync and any subset of the writes after it, and may tear the last of those writes in half.

pub const PAGE: usize = 256;

#[derive(Clone, Copy, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Op {
    Write(usize, [u8; PAGE]),
    Sync,
}

#[derive(Clone, Debug)]
pub struct Disk {
    pub pages: Vec<[u8; PAGE]>,
    /// Every write and sync in order, so any crash can be rebuilt afterwards.
    pub trace: Vec<Op>,
    pub syncs: u64,
    pub writes: u64,
}

impl Disk {
    pub fn new() -> Disk {
        Disk { pages: Vec::new(), trace: Vec::new(), syncs: 0, writes: 0 }
    }
    pub fn len(&self) -> usize {
        self.pages.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
    pub fn read(&self, no: usize) -> [u8; PAGE] {
        self.pages[no]
    }
    pub fn write(&mut self, no: usize, bytes: [u8; PAGE]) {
        while self.pages.len() <= no {
            self.pages.push([0; PAGE]);
        }
        self.pages[no] = bytes;
        self.trace.push(Op::Write(no, bytes));
        self.writes += 1;
    }
    /// The durability barrier (fsync): every write before it survives any crash after it.
    pub fn sync(&mut self) {
        self.trace.push(Op::Sync);
        self.syncs += 1;
    }

    /// The file after a crash that happened just before operation `upto` of the trace: everything up to the last sync before
    /// that point, plus the subset of the writes after that sync chosen by `mask` (bit i keeps pending write i). If `tear` is
    /// above 0, the last kept write reaches the disk only for its first `tear` bytes.
    pub fn crash_at(&self, upto: usize, mask: u64, tear: usize) -> Disk {
        let last_sync = self.trace[..upto].iter().rposition(|o| matches!(o, Op::Sync));
        let split = last_sync.map_or(0, |i| i + 1);
        let mut pages: Vec<[u8; PAGE]> = Vec::new();
        let put = |pages: &mut Vec<[u8; PAGE]>, no: usize, bytes: &[u8], len: usize| {
            while pages.len() <= no {
                pages.push([0; PAGE]);
            }
            pages[no][..len].copy_from_slice(&bytes[..len]);
        };
        for op in &self.trace[..split] {
            if let Op::Write(no, b) = op {
                put(&mut pages, *no, b, PAGE);
            }
        }
        let pending: Vec<(usize, [u8; PAGE])> = self.trace[split..upto]
            .iter()
            .filter_map(|o| if let Op::Write(n, b) = o { Some((*n, *b)) } else { None })
            .collect();
        let kept: Vec<usize> = (0..pending.len()).filter(|i| (mask >> (*i % 64)) & 1 == 1).collect();
        for (n, i) in kept.iter().enumerate() {
            let (no, b) = pending[*i];
            let len = if tear > 0 && n + 1 == kept.len() { tear.min(PAGE) } else { PAGE };
            put(&mut pages, no, &b, len);
        }
        Disk { pages, trace: Vec::new(), syncs: 0, writes: 0 }
    }
    /// Operation indexes just after each sync, for choosing crash points.
    pub fn sync_points(&self) -> Vec<usize> {
        self.trace.iter().enumerate().filter(|(_, o)| matches!(o, Op::Sync)).map(|(i, _)| i + 1).collect()
    }
}

impl Default for Disk {
    fn default() -> Self {
        Disk::new()
    }
}

pub fn checksum(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    h
}
