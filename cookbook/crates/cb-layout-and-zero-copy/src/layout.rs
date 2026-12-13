//! The size, alignment and field offsets that the compiler gives a type, asserted rather than assumed.
//!
//! Rust may reorder the fields of a plain struct, and does, to remove padding. `repr(C)` fixes the order to the written
//! one, as C would, and then padding follows from alignment. `repr(packed)` removes padding and with it alignment, which
//! makes references to fields unsound. `repr(transparent)` promises that a one-field wrapper has the same layout and the
//! same calling convention as its field. Niches let `Option` of some types cost nothing.

use std::mem::{align_of, offset_of, size_of};
use std::num::{NonZeroU32, NonZeroU64};

/// Four fields in an unlucky order. With the default representation the compiler reorders them.
pub struct Loose {
    pub a: u8,
    pub b: u64,
    pub c: u8,
    pub d: u32,
}

/// The same fields, in the written order. A 1-byte field, then an 8-byte one that needs a multiple of 8, then more.
#[repr(C)]
pub struct LooseC {
    pub a: u8,
    pub b: u64,
    pub c: u8,
    pub d: u32,
}

/// The same fields, largest first, with `repr(C)`: no padding between them, and 2 bytes of tail padding.
#[repr(C)]
pub struct SortedC {
    pub b: u64,
    pub d: u32,
    pub a: u8,
    pub c: u8,
}

/// The same fields in the written order with no padding at all. Fields are read unaligned; never take a reference to one.
#[repr(C, packed)]
pub struct PackedC {
    pub a: u8,
    pub b: u64,
    pub c: u8,
    pub d: u32,
}

/// A newtype whose layout and calling convention are those of `f64`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meters(pub f64);

/// A type whose size is one whole cache line, for padding hot data apart.
#[repr(C, align(64))]
pub struct CacheLine(pub [u8; 64]);

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: &'static str,
    pub size: usize,
    pub align: usize,
    pub offsets: Vec<(&'static str, usize)>,
}

fn row(name: &'static str, size: usize, align: usize, offsets: Vec<(&'static str, usize)>) -> Row {
    Row { name, size, align, offsets }
}

/// Size, alignment and offsets of the four struct layouts.
pub fn structs() -> Vec<Row> {
    vec![
        row("Loose (default repr)", size_of::<Loose>(), align_of::<Loose>(), vec![("a", offset_of!(Loose, a)), ("b", offset_of!(Loose, b)), ("c", offset_of!(Loose, c)), ("d", offset_of!(Loose, d))]),
        row("LooseC (repr(C), unlucky order)", size_of::<LooseC>(), align_of::<LooseC>(), vec![("a", offset_of!(LooseC, a)), ("b", offset_of!(LooseC, b)), ("c", offset_of!(LooseC, c)), ("d", offset_of!(LooseC, d))]),
        row("SortedC (repr(C), largest first)", size_of::<SortedC>(), align_of::<SortedC>(), vec![("b", offset_of!(SortedC, b)), ("d", offset_of!(SortedC, d)), ("a", offset_of!(SortedC, a)), ("c", offset_of!(SortedC, c))]),
        row("PackedC (repr(C, packed))", size_of::<PackedC>(), align_of::<PackedC>(), vec![("a", offset_of!(PackedC, a)), ("b", offset_of!(PackedC, b)), ("c", offset_of!(PackedC, c)), ("d", offset_of!(PackedC, d))]),
    ]
}

/// What `Option<T>` costs for several `T`: the size of `T` and of `Option<T>`.
pub fn niches() -> Vec<(&'static str, usize, usize)> {
    vec![
        ("u32", size_of::<u32>(), size_of::<Option<u32>>()),
        ("NonZeroU32", size_of::<NonZeroU32>(), size_of::<Option<NonZeroU32>>()),
        ("NonZeroU64", size_of::<NonZeroU64>(), size_of::<Option<NonZeroU64>>()),
        ("&u8", size_of::<&u8>(), size_of::<Option<&u8>>()),
        ("Box<u8>", size_of::<Box<u8>>(), size_of::<Option<Box<u8>>>()),
        ("Vec<u8>", size_of::<Vec<u8>>(), size_of::<Option<Vec<u8>>>()),
        ("String", size_of::<String>(), size_of::<Option<String>>()),
        ("bool", size_of::<bool>(), size_of::<Option<bool>>()),
        ("Option<bool>", size_of::<Option<bool>>(), size_of::<Option<Option<bool>>>()),
        ("char", size_of::<char>(), size_of::<Option<char>>()),
        ("u8", size_of::<u8>(), size_of::<Option<u8>>()),
    ]
}

/// Reads field `b` of a packed value. Taking `&p.b` would be a reference to a possibly unaligned `u64`, which is
/// undefined behaviour; the compiler rejects it. Copying the field out first, or reading it unaligned, is fine.
pub fn packed_b(p: &PackedC) -> u64 {
    let b = p.b; // a copy: the compiler emits an unaligned load
    b
}

/// Reinterprets a slice of `u32` as a slice of the transparent wrapper. This is sound because `repr(transparent)` promises
/// the same layout, so size and alignment of the element are unchanged.
pub fn as_ids(v: &[u32]) -> &[Id] {
    // SAFETY: `Id` is `repr(transparent)` over `u32`, so the pointer, length, alignment and validity are identical.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const Id, v.len()) }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Id(pub u32);

/// An `extern "C"` function that takes and returns the wrapper.
pub extern "C" fn double_meters(m: Meters) -> Meters {
    Meters(m.0 * 2.0)
}

/// Calls `double_meters` through a pointer typed as taking a plain `f64`. The call is sound because `repr(transparent)`
/// guarantees the wrapper is passed exactly as its field is. For a default-repr struct the language promises nothing like it.
pub fn double_through_f64(x: f64) -> f64 {
    // SAFETY: `Meters` is `repr(transparent)` over `f64`, and both functions use the C calling convention, so the two
    // signatures have the same ABI.
    let f: extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(double_meters as extern "C" fn(Meters) -> Meters) };
    f(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_layouts_have_the_expected_sizes_and_offsets() {
        let s = structs();
        let by = |n: &str| s.iter().find(|r| r.name.starts_with(n)).unwrap();
        // default repr: reordered to remove padding
        assert_eq!(by("Loose (").size, 16);
        // repr(C) in the written order: 1 + 7 pad, 8, 1 + 3 pad, 4 = 24
        let l = by("LooseC");
        assert_eq!((l.size, l.align), (24, 8));
        assert_eq!(l.offsets, vec![("a", 0), ("b", 8), ("c", 16), ("d", 20)]);
        // largest first: 8, 4, 1, 1 = 14, rounded to 16
        let sc = by("SortedC");
        assert_eq!((sc.size, sc.align), (16, 8));
        assert_eq!(sc.offsets, vec![("b", 0), ("d", 8), ("a", 12), ("c", 13)]);
        // packed: 1 + 8 + 1 + 4, alignment 1
        let p = by("PackedC");
        assert_eq!((p.size, p.align), (14, 1));
        assert_eq!(p.offsets, vec![("a", 0), ("b", 1), ("c", 9), ("d", 10)]);
    }

    #[test]
    fn niches_make_option_free_for_pointers_and_nonzero_integers_only() {
        for (name, t, o) in niches() {
            match name {
                "u32" | "u8" => assert!(o > t, "{name}"),
                "NonZeroU32" | "NonZeroU64" | "&u8" | "Box<u8>" | "Vec<u8>" | "String" | "char" | "bool" | "Option<bool>" => assert_eq!(t, o, "{name}"),
                _ => unreachable!(),
            }
        }
        assert_eq!(size_of::<Option<u32>>(), 8);
        assert_eq!(size_of::<Option<u8>>(), 2);
    }

    #[test]
    fn a_packed_field_is_read_by_copy() {
        let p = PackedC { a: 1, b: 0x0102_0304_0506_0708, c: 2, d: 3 };
        assert_eq!(packed_b(&p), 0x0102_0304_0506_0708);
        let addr = std::ptr::addr_of!(p.b);
        // SAFETY: `addr` points at the 8 bytes of `b` inside `p`; the read does not assume alignment.
        assert_eq!(unsafe { addr.read_unaligned() }, 0x0102_0304_0506_0708);
        assert_eq!(addr as usize % 8, (p_addr(&p) + 1) % 8);
    }

    fn p_addr(p: &PackedC) -> usize {
        p as *const PackedC as usize
    }

    #[test]
    fn transparent_wrappers_share_layout_and_calling_convention() {
        assert_eq!(size_of::<Meters>(), size_of::<f64>());
        assert_eq!(align_of::<Meters>(), align_of::<f64>());
        assert_eq!(size_of::<Id>(), 4);
        assert_eq!(double_through_f64(21.5), 43.0);
        let v = [1u32, 2, 3];
        assert_eq!(as_ids(&v), &[Id(1), Id(2), Id(3)]);
        assert_eq!(size_of::<CacheLine>(), 64);
        assert_eq!(align_of::<CacheLine>(), 64);
    }
}
