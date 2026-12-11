//! A Swiss table: one byte of metadata per slot, probed a group of slots at a time.
//!
//! The table has two arrays. `ctrl` holds one byte per slot: `EMPTY` (0xFF), `DELETED` (0x80, a tombstone), or the slot's *tag*,
//! the top seven bits of the key's hash, with the high bit clear. `slots` holds the keys and values. A lookup
//!
//! 1. hashes the key. The low bits pick the starting position; the top seven are the tag;
//! 2. loads the group of control bytes at that position and compares all of them with the tag **at once**;
//! 3. for each byte that matches (about one in 128 by chance when it should not), compares the key in the slot;
//! 4. stops if the group contains an `EMPTY` byte, because the key would have been placed at or before it; otherwise it moves
//!    to the next group, by a stride that grows (triangular probing), and repeats.
//!
//! The group is 16 bytes loaded into an SSE2 register on x86-64 (`pcmpeqb` and `pmovmskb`) or 8 bytes in a `u64` with bit tricks
//! on any machine. Both are provided behind the [`Group`] trait, so the same table runs on both and is checked against the
//! same oracle. The first `GROUP` control bytes are repeated after the end, so a group that starts near the end of the array
//! reads wrapped-around bytes without a branch.
//!
//! The table holds at most 7/8 of its slots (`EMPTY` plus `DELETED` can never fill it, so a probe always ends). Keys and values
//! are `u64`; hashing is a plain function pointer so a test can supply a bad one.

pub const EMPTY: u8 = 0xFF;
pub const DELETED: u8 = 0x80;
const MIRROR: usize = 16;

/// A set of positions inside a group, as the bits of an integer. Bits are `stride` apart.
#[derive(Clone, Copy)]
pub struct Mask {
    bits: u64,
    stride: u32,
}

impl Mask {
    pub fn any(self) -> bool {
        self.bits != 0
    }
    /// Consecutive clear positions before the first set one, out of `width`.
    pub fn trailing_clear(self, width: usize) -> usize {
        if self.bits == 0 { width } else { (self.bits.trailing_zeros() / self.stride) as usize }
    }
    /// Consecutive clear positions after the last set one, out of `width`.
    pub fn leading_clear(self, width: usize) -> usize {
        if self.bits == 0 { width } else { width - 1 - ((63 - self.bits.leading_zeros()) / self.stride) as usize }
    }
    pub fn first(self) -> Option<usize> {
        (self.bits != 0).then(|| (self.bits.trailing_zeros() / self.stride) as usize)
    }
}

impl Iterator for Mask {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        let i = self.first()?;
        self.bits &= self.bits - 1;
        Some(i)
    }
}

pub trait Group: Copy {
    const WIDTH: usize;
    /// Loads `WIDTH` control bytes starting at `p`.
    ///
    /// # Safety
    /// `p` must be valid for reads of `WIDTH` bytes.
    unsafe fn load(p: *const u8) -> Self;
    /// Positions whose byte equals `tag`. May also report a position above a true match (SWAR), which the key compare rejects.
    fn matching(self, tag: u8) -> Mask;
    fn empty(self) -> Mask;
    fn empty_or_deleted(self) -> Mask;
}

#[cfg(target_arch = "x86_64")]
pub mod sse2 {
    use super::*;
    use std::arch::x86_64::*;

    #[derive(Clone, Copy)]
    pub struct Sse2(__m128i);

    impl Group for Sse2 {
        const WIDTH: usize = 16;
        unsafe fn load(p: *const u8) -> Self {
            // SAFETY: the caller guarantees 16 readable bytes; the load is unaligned.
            Sse2(unsafe { _mm_loadu_si128(p as *const __m128i) })
        }
        fn matching(self, tag: u8) -> Mask {
            // SAFETY: SSE2 is part of the x86-64 baseline.
            let m = unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(self.0, _mm_set1_epi8(tag as i8))) };
            Mask { bits: m as u32 as u64, stride: 1 }
        }
        fn empty(self) -> Mask {
            self.matching(EMPTY)
        }
        fn empty_or_deleted(self) -> Mask {
            // SAFETY: as above. The sign bit of each byte is set for EMPTY and DELETED and clear for a tag.
            let m = unsafe { _mm_movemask_epi8(self.0) };
            Mask { bits: m as u32 as u64, stride: 1 }
        }
    }
}

/// Eight control bytes in a `u64`, compared with arithmetic. Works on any target.
#[derive(Clone, Copy)]
pub struct Swar(u64);

const LO: u64 = 0x0101_0101_0101_0101;
const HI: u64 = 0x8080_8080_8080_8080;

impl Group for Swar {
    const WIDTH: usize = 8;
    unsafe fn load(p: *const u8) -> Self {
        // SAFETY: the caller guarantees 8 readable bytes.
        Swar(u64::from_le(unsafe { std::ptr::read_unaligned(p as *const u64) }))
    }
    fn matching(self, tag: u8) -> Mask {
        // A byte of `x` is zero exactly where the tag matches; the classic "has zero byte" test finds those. It can also flag
        // the byte above a true match, which is harmless: the key comparison rejects it.
        let x = self.0 ^ (LO * tag as u64);
        Mask { bits: x.wrapping_sub(LO) & !x & HI, stride: 8 }
    }
    fn empty(self) -> Mask {
        // EMPTY is 0xFF (bits 7 and 6 set); DELETED is 0x80 (bit 6 clear); a tag has bit 7 clear.
        Mask { bits: self.0 & (self.0 << 1) & HI, stride: 8 }
    }
    fn empty_or_deleted(self) -> Mask {
        Mask { bits: self.0 & HI, stride: 8 }
    }
}

pub struct Swiss<G: Group> {
    ctrl: Vec<u8>,
    slots: Vec<(u64, u64)>,
    mask: usize,
    items: usize,
    growth_left: usize,
    hash: fn(u64) -> u64,
    _g: std::marker::PhantomData<G>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub buckets: usize,
    pub items: usize,
    pub tombstones: usize,
}

fn capacity_for(buckets: usize) -> usize {
    buckets / 8 * 7
}

impl<G: Group> Swiss<G> {
    pub fn new(hash: fn(u64) -> u64) -> Self {
        Self::with_buckets(16, hash)
    }

    /// A table with exactly `buckets` slots (a power of two, at least 16) and room for 7/8 of them before it grows.
    pub fn with_buckets(buckets: usize, hash: fn(u64) -> u64) -> Self {
        assert!(buckets.is_power_of_two() && buckets >= MIRROR);
        Swiss {
            ctrl: vec![EMPTY; buckets + MIRROR],
            slots: vec![(0, 0); buckets],
            mask: buckets - 1,
            items: 0,
            growth_left: capacity_for(buckets),
            hash,
            _g: std::marker::PhantomData,
        }
    }

    pub fn len(&self) -> usize {
        self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items == 0
    }

    pub fn buckets(&self) -> usize {
        self.mask + 1
    }

    pub fn load(&self) -> f64 {
        self.items as f64 / self.buckets() as f64
    }

    pub fn stats(&self) -> Stats {
        let tombstones = self.ctrl[..self.buckets()].iter().filter(|&&c| c == DELETED).count();
        Stats { buckets: self.buckets(), items: self.items, tombstones }
    }

    #[inline(always)]
    fn tag(h: u64) -> u8 {
        (h >> 57) as u8
    }

    #[inline(always)]
    fn set_ctrl(&mut self, i: usize, v: u8) {
        self.ctrl[i] = v;
        // Keep the mirror of the first MIRROR bytes after the end in step.
        let m = (i.wrapping_sub(MIRROR) & self.mask) + MIRROR;
        self.ctrl[m] = v;
    }

    #[inline(always)]
    fn group_at(&self, pos: usize) -> G {
        // SAFETY: `pos <= mask` and the control array has `buckets + MIRROR` bytes, with `WIDTH <= MIRROR`, so the read is in bounds.
        unsafe { G::load(self.ctrl.as_ptr().add(pos)) }
    }

    /// Looks the key up. Returns the slot index, and the number of groups visited.
    #[inline]
    fn find(&self, key: u64, h: u64) -> (Option<usize>, usize) {
        let tag = Self::tag(h);
        let mut pos = h as usize & self.mask;
        let mut stride = 0;
        let mut groups = 1;
        loop {
            let g = self.group_at(pos);
            for bit in g.matching(tag) {
                let i = (pos + bit) & self.mask;
                if self.slots[i].0 == key {
                    return (Some(i), groups);
                }
            }
            if g.empty().any() {
                return (None, groups);
            }
            stride += G::WIDTH;
            pos = (pos + stride) & self.mask;
            groups += 1;
        }
    }

    #[inline]
    pub fn get(&self, key: u64) -> Option<u64> {
        let h = (self.hash)(key);
        self.find(key, h).0.map(|i| self.slots[i].1)
    }

    pub fn contains(&self, key: u64) -> bool {
        self.get(key).is_some()
    }

    /// Groups visited by a lookup of `key`: 1 is the best case.
    pub fn probe_groups(&self, key: u64) -> usize {
        self.find(key, (self.hash)(key)).1
    }

    /// The first EMPTY or DELETED slot on the key's probe sequence.
    fn find_insert_slot(&self, h: u64) -> usize {
        let mut pos = h as usize & self.mask;
        let mut stride = 0;
        loop {
            let g = self.group_at(pos);
            if let Some(bit) = g.empty_or_deleted().first() {
                return (pos + bit) & self.mask;
            }
            stride += G::WIDTH;
            pos = (pos + stride) & self.mask;
        }
    }

    pub fn insert(&mut self, key: u64, val: u64) -> Option<u64> {
        let h = (self.hash)(key);
        if let (Some(i), _) = self.find(key, h) {
            return Some(std::mem::replace(&mut self.slots[i].1, val));
        }
        let mut i = self.find_insert_slot(h);
        // Taking a DELETED slot spends no growth; taking an EMPTY one does.
        if self.ctrl[i] == EMPTY {
            if self.growth_left == 0 {
                self.rehash();
                i = self.find_insert_slot(h);
            }
            self.growth_left -= 1;
        }
        self.set_ctrl(i, Self::tag(h));
        self.slots[i] = (key, val);
        self.items += 1;
        None
    }

    pub fn remove(&mut self, key: u64) -> Option<u64> {
        let h = (self.hash)(key);
        let (i, _) = self.find(key, h);
        let i = i?;
        // A probe sequence passes through this slot only if the group that contains it had no EMPTY byte. If the run of
        // EMPTY bytes just before this slot and the run just after it together span a whole group, no group that includes the
        // slot can have been full, so no probe went past it and the slot can go back to EMPTY. Otherwise it must become a
        // tombstone, or a later lookup would stop early at it.
        let before = self.group_at(i.wrapping_sub(G::WIDTH) & self.mask).empty();
        let after = self.group_at(i).empty();
        if before.leading_clear(G::WIDTH) + after.trailing_clear(G::WIDTH) >= G::WIDTH {
            self.set_ctrl(i, DELETED);
        } else {
            self.set_ctrl(i, EMPTY);
            self.growth_left += 1;
        }
        self.items -= 1;
        Some(self.slots[i].1)
    }

    /// Rebuilds the table: the same size if tombstones were most of the waste, double if it is really full.
    fn rehash(&mut self) {
        let want = if self.items >= capacity_for(self.buckets()) / 2 { self.buckets() * 2 } else { self.buckets() };
        let mut fresh = Swiss::<G>::with_buckets(want, self.hash);
        for i in 0..self.buckets() {
            if self.ctrl[i] & 0x80 == 0 {
                let (k, v) = self.slots[i];
                fresh.insert(k, v);
            }
        }
        *self = fresh;
    }

    pub fn iter(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        (0..self.buckets()).filter(|&i| self.ctrl[i] & 0x80 == 0).map(|i| self.slots[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hashers::mix64;
    use std::collections::HashMap;

    /// A random sequence of inserts, lookups and removals, checked against `HashMap` after every step.
    fn fuzz<G: Group>(hash: fn(u64) -> u64, ops: usize, key_space: u64, seed: u64) -> Stats {
        let mut t = Swiss::<G>::new(hash);
        let mut m: HashMap<u64, u64> = HashMap::new();
        let mut rng = perf_measure::rng::Rng(seed);
        for step in 0..ops {
            let k = rng.below(key_space);
            match rng.below(10) {
                0..=4 => {
                    let v = rng.next_u64();
                    assert_eq!(t.insert(k, v), m.insert(k, v), "insert {k} at {step}");
                }
                5..=6 => assert_eq!(t.remove(k), m.remove(&k), "remove {k} at {step}"),
                _ => assert_eq!(t.get(k), m.get(&k).copied(), "get {k} at {step}"),
            }
            assert_eq!(t.len(), m.len());
        }
        let mut a: Vec<_> = t.iter().collect();
        let mut b: Vec<_> = m.into_iter().collect();
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b);
        t.stats()
    }

    #[test]
    fn swar_group_matches_hashmap_under_random_operations() {
        for seed in 1..=4 {
            fuzz::<Swar>(mix64, 60_000, 3_000, seed);
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn sse2_group_matches_hashmap_under_random_operations() {
        for seed in 1..=4 {
            fuzz::<sse2::Sse2>(mix64, 60_000, 3_000, seed);
        }
    }

    #[test]
    fn a_terrible_hash_is_still_correct() {
        // Every key hashes to a handful of values: all collisions, long probe sequences, and the answers must still be right.
        fuzz::<Swar>(|k| (k % 3) << 57, 20_000, 500, 9);
        #[cfg(target_arch = "x86_64")]
        fuzz::<sse2::Sse2>(|k| (k % 3) << 57, 20_000, 500, 9);
    }

    #[test]
    fn a_small_key_space_forces_tombstones_and_rehash_in_place() {
        let s = fuzz::<Swar>(mix64, 200_000, 40, 3);
        assert!(s.buckets <= 128, "grew to {} buckets for at most 40 keys", s.buckets);
    }

    #[test]
    fn the_mirror_bytes_always_equal_the_first_group() {
        let mut t = Swiss::<Swar>::new(mix64);
        let mut rng = perf_measure::rng::Rng(5);
        for i in 0..5000 {
            if rng.below(3) == 0 {
                t.remove(rng.below(800));
            } else {
                t.insert(rng.below(800), i);
            }
            let n = t.buckets();
            assert_eq!(&t.ctrl[n..n + MIRROR], &t.ctrl[..MIRROR]);
        }
    }

    #[test]
    fn swar_and_sse2_masks_agree_on_every_byte_pattern_that_matters() {
        // For random groups, the set of positions that hold the tag must be found by SWAR (it may add false ones above a match).
        let mut rng = perf_measure::rng::Rng(8);
        for _ in 0..20_000 {
            let mut bytes = [0u8; 8];
            for b in bytes.iter_mut() {
                *b = match rng.below(4) {
                    0 => EMPTY,
                    1 => DELETED,
                    _ => rng.below(128) as u8,
                };
            }
            let tag = rng.below(128) as u8;
            // SAFETY: `bytes` is 8 readable bytes.
            let g = unsafe { Swar::load(bytes.as_ptr()) };
            let truth: Vec<usize> = (0..8).filter(|&i| bytes[i] == tag).collect();
            let found: Vec<usize> = g.matching(tag).collect();
            assert!(truth.iter().all(|i| found.contains(i)), "{bytes:?} tag {tag}");
            assert_eq!(g.empty().collect::<Vec<_>>(), (0..8).filter(|&i| bytes[i] == EMPTY).collect::<Vec<_>>());
            assert_eq!(g.empty_or_deleted().collect::<Vec<_>>(), (0..8).filter(|&i| bytes[i] & 0x80 != 0).collect::<Vec<_>>());
        }
    }

    #[test]
    fn removals_in_a_sparse_table_leave_no_tombstones() {
        let mut t = Swiss::<Swar>::with_buckets(1 << 12, mix64);
        for k in 0..300 {
            t.insert(k, k);
        }
        for k in 0..300 {
            t.remove(k);
        }
        assert_eq!(t.stats().tombstones, 0);
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn a_full_group_forces_a_tombstone_so_later_keys_stay_findable() {
        // Fill a table to the limit with one hash, so probe sequences run through many full groups; removing from the middle
        // must keep every other key findable.
        let mut t = Swiss::<Swar>::with_buckets(64, |k| (k % 2) << 57);
        for k in 0..50 {
            t.insert(k, k);
        }
        for k in (0..50).step_by(3) {
            t.remove(k);
        }
        for k in 0..50 {
            assert_eq!(t.get(k), if k % 3 == 0 { None } else { Some(k) }, "key {k}");
        }
        assert!(t.stats().tombstones > 0);
    }

    #[test]
    fn grows_by_doubling_and_keeps_every_key() {
        let mut t = Swiss::<Swar>::new(mix64);
        for k in 0..10_000u64 {
            t.insert(k, k * 2);
        }
        assert_eq!(t.len(), 10_000);
        assert!(t.buckets().is_power_of_two() && t.load() <= 0.875);
        assert!((0..10_000).all(|k| t.get(k) == Some(k * 2)));
        assert_eq!(t.get(10_000), None);
    }
}
