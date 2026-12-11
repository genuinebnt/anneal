//! A model of live memory, and a fuzzer that checks any allocator against it.
//!
//! The model is a map from the start address of each live block to its size. After every allocation it checks four things:
//! the pointer is not null, it is aligned as asked, it does not overlap any live block, and the memory is writable. Each
//! block is filled with a byte pattern unique to it, and the pattern is checked again before the block is freed, so a block
//! handed out twice, or a write that strays into a neighbour, is caught where it happens and not three frees later.
//!
//! Any allocator that implements `GlobalAlloc` can be fuzzed, including the system allocator, as a control that the fuzzer
//! itself does not raise false alarms.

use perf_measure::rng::Rng;
use std::alloc::{GlobalAlloc, Layout};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Summary {
    pub allocs: usize,
    pub frees: usize,
    pub reallocs: usize,
    pub peak_live_blocks: usize,
    pub peak_live_bytes: usize,
}

/// Live blocks: start address to size.
#[derive(Default)]
pub struct Model {
    live: BTreeMap<usize, usize>,
    bytes: usize,
}

impl Model {
    pub fn insert(&mut self, p: *mut u8, layout: Layout) -> Result<(), String> {
        let start = p as usize;
        if p.is_null() {
            return Err("allocation returned null".into());
        }
        if !start.is_multiple_of(layout.align()) {
            return Err(format!("{start:#x} is not aligned to {}", layout.align()));
        }
        let end = start + layout.size();
        if let Some((&s, &n)) = self.live.range(..=start).next_back() {
            if s + n > start && n > 0 && layout.size() > 0 {
                return Err(format!("block {start:#x}+{} overlaps live block {s:#x}+{n}", layout.size()));
            }
        }
        if let Some((&s, &n)) = self.live.range(start + 1..).next() {
            if s < end && n > 0 {
                return Err(format!("block {start:#x}+{} overlaps live block {s:#x}+{n}", layout.size()));
            }
        }
        if self.live.insert(start, layout.size()).is_some() {
            return Err(format!("address {start:#x} handed out twice"));
        }
        self.bytes += layout.size();
        Ok(())
    }

    pub fn remove(&mut self, p: *mut u8) -> Result<usize, String> {
        match self.live.remove(&(p as usize)) {
            Some(n) => {
                self.bytes -= n;
                Ok(n)
            }
            None => Err(format!("{:#x} freed but not live", p as usize)),
        }
    }

    pub fn blocks(&self) -> usize {
        self.live.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

struct Block {
    ptr: *mut u8,
    layout: Layout,
    pattern: u8,
}

fn fill(b: &Block) {
    // SAFETY: the block is live, `layout.size()` bytes long and writable.
    unsafe { std::ptr::write_bytes(b.ptr, b.pattern, b.layout.size()) };
}

fn check(b: &Block, upto: usize) -> Result<(), String> {
    // SAFETY: the block is live and at least `upto` bytes long.
    let s = unsafe { std::slice::from_raw_parts(b.ptr, upto) };
    match s.iter().position(|&x| x != b.pattern) {
        None => Ok(()),
        Some(i) => Err(format!("block {:#x}+{} was corrupted at byte {i}: expected {:#x}, found {:#x}", b.ptr as usize, b.layout.size(), b.pattern, s[i])),
    }
}

fn pick_size(r: &mut Rng) -> usize {
    match r.below(100) {
        0..=69 => 1 + r.below(128) as usize,
        70..=94 => 129 + r.below(1920) as usize,
        _ => 2049 + r.below(18_000) as usize,
    }
}

fn pick_align(r: &mut Rng) -> usize {
    [1, 2, 4, 8, 8, 8, 16, 16, 32, 64][r.below(10) as usize]
}

/// Runs `ops` random operations against `a` with at most `max_live` blocks live, and returns the first violation found.
pub fn fuzz<A: GlobalAlloc>(a: &A, ops: usize, seed: u64, max_live: usize) -> Result<Summary, String> {
    let mut r = Rng(seed);
    let mut model = Model::default();
    let mut live: Vec<Block> = Vec::new();
    let mut sum = Summary::default();
    let mut next_pattern = 0u8;
    for _ in 0..ops {
        let roll = r.below(100);
        if live.is_empty() || (roll < 50 && live.len() < max_live) {
            let layout = Layout::from_size_align(pick_size(&mut r), pick_align(&mut r)).unwrap();
            // SAFETY: the layout has a non-zero size.
            let ptr = unsafe { a.alloc(layout) };
            model.insert(ptr, layout)?;
            next_pattern = next_pattern.wrapping_add(37).max(1);
            let b = Block { ptr, layout, pattern: next_pattern };
            fill(&b);
            live.push(b);
            sum.allocs += 1;
        } else if roll < 90 {
            let i = r.below(live.len() as u64) as usize;
            let b = live.swap_remove(i);
            check(&b, b.layout.size())?;
            model.remove(b.ptr)?;
            // SAFETY: the block is live and freed once with the layout it was allocated with.
            unsafe { a.dealloc(b.ptr, b.layout) };
            sum.frees += 1;
        } else {
            let i = r.below(live.len() as u64) as usize;
            let b = live.swap_remove(i);
            check(&b, b.layout.size())?;
            let new_size = pick_size(&mut r);
            model.remove(b.ptr)?;
            // SAFETY: the block is live; `new_size` is non-zero and the alignment is unchanged.
            let np = unsafe { a.realloc(b.ptr, b.layout, new_size) };
            let nl = Layout::from_size_align(new_size, b.layout.align()).unwrap();
            model.insert(np, nl)?;
            let kept = b.layout.size().min(new_size);
            let nb = Block { ptr: np, layout: nl, pattern: b.pattern };
            check(&nb, kept).map_err(|e| format!("realloc lost data: {e}"))?;
            fill(&nb);
            live.push(nb);
            sum.reallocs += 1;
        }
        sum.peak_live_blocks = sum.peak_live_blocks.max(model.blocks());
        sum.peak_live_bytes = sum.peak_live_bytes.max(model.bytes());
    }
    for b in live {
        check(&b, b.layout.size())?;
        model.remove(b.ptr)?;
        // SAFETY: live and freed once with its own layout.
        unsafe { a.dealloc(b.ptr, b.layout) };
        sum.frees += 1;
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::System;

    fn l(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn the_model_catches_overlap_misalignment_null_and_double_free() {
        let mut m = Model::default();
        let base = 0x1000usize as *mut u8;
        m.insert(base, l(64, 8)).unwrap();
        assert!(m.insert(0x1020usize as *mut u8, l(16, 8)).is_err(), "inside a live block");
        assert!(m.insert(0x0ff0usize as *mut u8, l(32, 8)).is_err(), "overlaps the start of a live block");
        assert!(m.insert(0x1041usize as *mut u8, l(8, 8)).is_err(), "misaligned");
        assert!(m.insert(std::ptr::null_mut(), l(8, 8)).is_err());
        assert!(m.insert(0x1040usize as *mut u8, l(8, 8)).is_ok(), "adjacent is fine");
        assert_eq!(m.remove(base), Ok(64));
        assert!(m.remove(base).is_err(), "double free");
        assert_eq!(m.blocks(), 1);
    }

    /// An allocator that hands out the same block to the next caller while the first is live.
    struct Broken;
    // SAFETY: deliberately wrong, used only to check that the fuzzer notices; never installed as a global allocator.
    unsafe impl GlobalAlloc for Broken {
        unsafe fn alloc(&self, _l: Layout) -> *mut u8 {
            static BUF: std::sync::Mutex<usize> = std::sync::Mutex::new(0);
            let mut g = BUF.lock().unwrap();
            if *g == 0 {
                // SAFETY: forwarded.
                *g = unsafe { System.alloc(Layout::from_size_align(1 << 16, 64).unwrap()) } as usize;
            }
            *g as *mut u8 // always the same address, whatever was asked
        }
        unsafe fn dealloc(&self, _p: *mut u8, _l: Layout) {}
    }

    #[test]
    fn the_fuzzer_accepts_the_system_allocator_and_rejects_a_broken_one() {
        let s = fuzz(&System, 20_000, 1, 200).unwrap();
        assert!(s.allocs > 1000 && s.frees > 1000 && s.reallocs > 100, "{s:?}");
        assert!(fuzz(&Broken, 200, 1, 50).is_err());
    }
}
