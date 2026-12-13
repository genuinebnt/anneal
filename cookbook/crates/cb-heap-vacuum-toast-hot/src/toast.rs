//! TOAST: values too big for a page are compressed, and if still big, cut into chunks stored in a side table.

use std::collections::BTreeMap;

/// A body longer than this is a candidate for compression and then out-of-line storage.
pub const THRESHOLD: usize = 200;
pub const CHUNK: usize = 64;

/// What the main tuple stores in place of the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Inline { compressed: bool, bytes: Vec<u8> },
    /// A pointer: the value lives in the toast table under `id`, `stored_len` bytes after compression.
    Toast { id: u64, raw_len: usize, stored_len: usize, compressed: bool },
}

impl Body {
    /// Bytes the main tuple pays for this column.
    pub fn tuple_bytes(&self) -> usize {
        match self {
            Body::Inline { bytes, .. } => bytes.len() + 1,
            Body::Toast { .. } => 17,
        }
    }
}

/// Run-length encoding, a stand-in for pglz or lz4: pairs of (count, byte).
pub fn compress(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let b = raw[i];
        let mut n = 1;
        while i + n < raw.len() && raw[i + n] == b && n < 255 {
            n += 1;
        }
        out.push(n as u8);
        out.push(b);
        i += n;
    }
    out
}

pub fn decompress(c: &[u8]) -> Vec<u8> {
    c.chunks(2).flat_map(|p| std::iter::repeat_n(p[1], p[0] as usize)).collect()
}

#[derive(Default)]
pub struct ToastTable {
    pub chunks: BTreeMap<(u64, u32), Vec<u8>>,
    next_id: u64,
}

impl ToastTable {
    /// Decide how to store `raw`: inline if small, compressed inline if that is enough, else compressed (if it helps) and chunked.
    pub fn store(&mut self, raw: &[u8]) -> Body {
        if raw.len() <= THRESHOLD {
            return Body::Inline { compressed: false, bytes: raw.to_vec() };
        }
        let c = compress(raw);
        let (compressed, data) = if c.len() < raw.len() * 3 / 4 { (true, c) } else { (false, raw.to_vec()) };
        if data.len() <= THRESHOLD {
            return Body::Inline { compressed, bytes: data };
        }
        self.next_id += 1;
        let id = self.next_id;
        for (seq, ch) in data.chunks(CHUNK).enumerate() {
            self.chunks.insert((id, seq as u32), ch.to_vec());
        }
        Body::Toast { id, raw_len: raw.len(), stored_len: data.len(), compressed }
    }

    /// Reading a toasted value: fetch its chunks in order, join, decompress.
    pub fn fetch(&self, b: &Body) -> Vec<u8> {
        match b {
            Body::Inline { compressed, bytes } => if *compressed { decompress(bytes) } else { bytes.clone() },
            Body::Toast { id, compressed, .. } => {
                let data: Vec<u8> = self.chunks.range((*id, 0)..(*id + 1, 0)).flat_map(|(_, c)| c.iter().copied()).collect();
                if *compressed { decompress(&data) } else { data }
            }
        }
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Delete every chunk whose value no live tuple version points to. Returns how many chunks were removed.
    pub fn retain(&mut self, live: &std::collections::BTreeSet<u64>) -> usize {
        let before = self.chunks.len();
        self.chunks.retain(|(id, _), _| live.contains(id));
        before - self.chunks.len()
    }
}
