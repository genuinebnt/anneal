//! A chunked bump arena. Chunks never move, so a handle stays valid until `reset`. Handles (chunk, offset, length) stand
//! in for references so the arena stays safe code and can still grow.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    chunk: u32,
    off: u32,
    len: u32,
}

pub struct Arena {
    chunks: Vec<Vec<u8>>,
    chunk_size: usize,
    pub chunks_allocated: u64,
}

impl Arena {
    pub fn new(chunk_size: usize) -> Arena {
        Arena { chunks: vec![], chunk_size: chunk_size.max(64), chunks_allocated: 0 }
    }

    pub fn alloc(&mut self, src: &[u8]) -> Handle {
        let need = src.len();
        let fits = self.chunks.last().is_some_and(|c| c.capacity() - c.len() >= need);
        if !fits {
            let cap = self.chunk_size.max(need);
            self.chunks.push(Vec::with_capacity(cap));
            self.chunks_allocated += 1;
        }
        let ci = self.chunks.len() - 1;
        let c = &mut self.chunks[ci];
        let off = c.len();
        c.extend_from_slice(src); // never reallocates: capacity was checked
        Handle { chunk: ci as u32, off: off as u32, len: need as u32 }
    }

    pub fn get(&self, h: Handle) -> &[u8] {
        &self.chunks[h.chunk as usize][h.off as usize..(h.off + h.len) as usize]
    }

    /// Forget everything; keep the first chunk's memory for the next query.
    pub fn reset(&mut self) {
        self.chunks.truncate(1);
        if let Some(c) = self.chunks.first_mut() {
            c.clear();
        }
    }

    pub fn bytes_used(&self) -> usize {
        self.chunks.iter().map(|c| c.len()).sum()
    }
}
