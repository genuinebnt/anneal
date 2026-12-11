//! Turning bytes into records without copying them, and the two checks that make it sound.
//!
//! A file of fixed-size binary records can be viewed in place as a slice of structs: no parsing, no allocation, no copy.
//! The cast is sound only if three things hold. The byte length must be a multiple of the record size. The start address
//! must be a multiple of the record's alignment, because a misaligned load is undefined behaviour in Rust even where the
//! hardware tolerates it. And every bit pattern of the right size must be a valid value, so no `bool`, `char`, enum or
//! reference fields, and no padding bytes (which would be uninitialized). A type that meets the last condition is `Pod`
//! ("plain old data"). This module is the small hand-written version of what the `bytemuck` crate provides.
//!
//! Byte order is the fourth condition. The cast reads the bytes in the machine's order, so a file written little-endian
//! reads wrongly on a big-endian machine. This module refuses to build on big-endian targets rather than answer wrongly.

#[cfg(target_endian = "big")]
compile_error!("cast.rs views little-endian files in place and is only correct on little-endian targets");

use std::mem::{align_of, size_of};

/// # Safety
/// Implementors must be `repr(C)` or `repr(transparent)`, contain no padding, and accept every bit pattern as valid.
pub unsafe trait Pod: Copy + 'static {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastError {
    /// The length is not a multiple of the record size.
    Size,
    /// The start address is not a multiple of the record's alignment.
    Alignment,
}

/// A 16-byte record: no padding (8 + 4 + 4) and every bit pattern is a valid value.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wire {
    pub ts: u64,
    pub price: u32,
    pub qty: u32,
}

// SAFETY: `Wire` is `repr(C)` with fields 8 + 4 + 4 bytes at offsets 0, 8, 12, so there is no padding, and integers accept
// every bit pattern.
unsafe impl Pod for Wire {}
const _: () = assert!(size_of::<Wire>() == 16 && align_of::<Wire>() == 8);

/// Views `bytes` as a slice of `T`, or says why that is not possible.
pub fn try_cast_slice<T: Pod>(bytes: &[u8]) -> Result<&[T], CastError> {
    if bytes.is_empty() {
        return Ok(&[]); // an empty slice's pointer is dangling and carries no alignment, so there is nothing to check
    }
    if !bytes.len().is_multiple_of(size_of::<T>()) {
        return Err(CastError::Size);
    }
    if !(bytes.as_ptr() as usize).is_multiple_of(align_of::<T>()) {
        return Err(CastError::Alignment);
    }
    // SAFETY: the length is a whole number of `T`, the pointer is aligned for `T`, `T: Pod` so any bytes are a valid `T`,
    // and the result borrows `bytes`, so the memory outlives it and is not mutated through another reference.
    Ok(unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const T, bytes.len() / size_of::<T>()) })
}

/// The copying alternative, for input that is not aligned: reads each record with an unaligned load into a new vector.
pub fn read_unaligned_all<T: Pod>(bytes: &[u8]) -> Result<Vec<T>, CastError> {
    if !bytes.len().is_multiple_of(size_of::<T>()) {
        return Err(CastError::Size);
    }
    Ok(bytes
        .chunks_exact(size_of::<T>())
        // SAFETY: each chunk is exactly `size_of::<T>()` bytes, `read_unaligned` needs no alignment, and `T: Pod`.
        .map(|c| unsafe { (c.as_ptr() as *const T).read_unaligned() })
        .collect())
}

/// The portable alternative: decode each field with `from_le_bytes`. Correct on any machine and any alignment.
pub fn decode_wire(bytes: &[u8]) -> Result<Vec<Wire>, CastError> {
    if !bytes.len().is_multiple_of(16) {
        return Err(CastError::Size);
    }
    Ok(bytes
        .chunks_exact(16)
        .map(|c| Wire { ts: u64::from_le_bytes(c[0..8].try_into().unwrap()), price: u32::from_le_bytes(c[8..12].try_into().unwrap()), qty: u32::from_le_bytes(c[12..16].try_into().unwrap()) })
        .collect())
}

pub fn encode_wire(recs: &[Wire]) -> Vec<u8> {
    let mut out = Vec::with_capacity(recs.len() * 16);
    for r in recs {
        out.extend_from_slice(&r.ts.to_le_bytes());
        out.extend_from_slice(&r.price.to_le_bytes());
        out.extend_from_slice(&r.qty.to_le_bytes());
    }
    out
}

/// A byte buffer whose start is aligned to 8, because it is backed by a `Vec<u64>`. A plain `Vec<u8>` promises only
/// alignment 1, and the allocator happens to give more, which is not something to rely on.
pub struct AlignedBytes {
    words: Vec<u64>,
    len: usize,
}

impl AlignedBytes {
    pub fn from_bytes(b: &[u8]) -> AlignedBytes {
        let mut words = vec![0u64; b.len().div_ceil(8)];
        // SAFETY: the vector holds at least `b.len()` bytes, and `u8` has alignment 1, so viewing it as bytes is sound.
        let bytes = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr() as *mut u8, words.len() * 8) };
        bytes[..b.len()].copy_from_slice(b);
        AlignedBytes { words, len: b.len() }
    }

    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `words` holds at least `len` initialized bytes.
        unsafe { std::slice::from_raw_parts(self.words.as_ptr() as *const u8, self.len) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perf_measure::rng::Rng;

    fn sample(n: usize) -> Vec<Wire> {
        let mut r = Rng(3);
        (0..n).map(|i| Wire { ts: i as u64 * 1000 + r.below(999), price: r.below(100_000) as u32, qty: r.below(10_000) as u32 }).collect()
    }

    #[test]
    fn the_three_readers_agree_on_aligned_input() {
        let recs = sample(1000);
        let buf = AlignedBytes::from_bytes(&encode_wire(&recs));
        assert_eq!(try_cast_slice::<Wire>(buf.as_bytes()).unwrap(), &recs[..]);
        assert_eq!(read_unaligned_all::<Wire>(buf.as_bytes()).unwrap(), recs);
        assert_eq!(decode_wire(buf.as_bytes()).unwrap(), recs);
    }

    #[test]
    fn a_misaligned_view_is_refused_and_the_copying_readers_still_work() {
        let recs = sample(100);
        let mut shifted = vec![0u8];
        shifted.extend(encode_wire(&recs));
        let aligned = AlignedBytes::from_bytes(&shifted);
        let view = &aligned.as_bytes()[1..]; // starts one byte past an 8-aligned address
        assert_eq!(try_cast_slice::<Wire>(view), Err(CastError::Alignment));
        assert_eq!(read_unaligned_all::<Wire>(view).unwrap(), recs);
        assert_eq!(decode_wire(view).unwrap(), recs);
    }

    #[test]
    fn a_length_that_is_not_a_whole_number_of_records_is_refused() {
        let buf = AlignedBytes::from_bytes(&[0u8; 17]);
        assert_eq!(try_cast_slice::<Wire>(buf.as_bytes()), Err(CastError::Size));
        assert_eq!(read_unaligned_all::<Wire>(buf.as_bytes()), Err(CastError::Size));
        assert_eq!(decode_wire(buf.as_bytes()), Err(CastError::Size));
        assert_eq!(try_cast_slice::<Wire>(&[]).unwrap().len(), 0);
    }

    #[test]
    fn the_encoding_is_little_endian_and_sixteen_bytes_a_record() {
        let b = encode_wire(&[Wire { ts: 1, price: 2, qty: 3 }]);
        assert_eq!(b, vec![1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]);
    }
}
