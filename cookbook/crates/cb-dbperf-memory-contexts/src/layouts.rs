//! The same list of byte strings held three ways.

use crate::arena::{Arena, Handle};

pub struct Boxed(pub Vec<Box<[u8]>>);
pub struct InArena {
    pub arena: Arena,
    pub handles: Vec<Handle>,
}
pub struct Packed {
    pub bytes: Vec<u8>,
    pub ends: Vec<u32>,
}

pub fn boxed(items: &[&[u8]]) -> Boxed {
    Boxed(items.iter().map(|s| s.to_vec().into_boxed_slice()).collect())
}

pub fn in_arena(items: &[&[u8]], chunk: usize) -> InArena {
    let mut arena = Arena::new(chunk);
    let handles = items.iter().map(|s| arena.alloc(s)).collect();
    InArena { arena, handles }
}

pub fn packed(items: &[&[u8]]) -> Packed {
    let total: usize = items.iter().map(|s| s.len()).sum();
    let mut bytes = Vec::with_capacity(total);
    let mut ends = Vec::with_capacity(items.len());
    for s in items {
        bytes.extend_from_slice(s);
        ends.push(bytes.len() as u32);
    }
    Packed { bytes, ends }
}

impl Boxed {
    pub fn get(&self, i: usize) -> &[u8] {
        &self.0[i]
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
impl InArena {
    pub fn get(&self, i: usize) -> &[u8] {
        self.arena.get(self.handles[i])
    }
    pub fn len(&self) -> usize {
        self.handles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.handles.is_empty()
    }
}
impl Packed {
    pub fn get(&self, i: usize) -> &[u8] {
        let s = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.bytes[s..self.ends[i] as usize]
    }
    pub fn len(&self) -> usize {
        self.ends.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}
