//! Elf-style erasing: a sensor value like 21.3 does not need all 52 mantissa bits to print back as 21.3. Zero the
//! low bits that are not needed, and the XOR with the previous value ends in long runs of zeros.

use crate::bits::{BitReader, BitWriter};
use crate::values::{GorillaXor, ValueCodec};

/// Elf-style: erase low mantissa bits that the decimal representation makes redundant, then Gorilla-XOR the result.
#[derive(Default)]
pub(crate) struct ElfXor {
    inner: GorillaXor,
}
/// Returns (decimal places d, erased value) when erasing is provably lossless.
pub(crate) fn elf_erase(v: f64) -> Option<(u32, f64)> {
    if !v.is_finite() || v == 0.0 || v.abs() < 1e-5 || v.abs() >= 1e15 {
        return None;
    }
    let s = format!("{v}");
    let d = s.split_once('.').map_or(0, |(_, f)| f.len());
    if d > 15 {
        return None;
    }
    let restores = |k: u32| {
        let e = f64::from_bits(v.to_bits() & !((1u64 << k) - 1));
        format!("{e:.d$}")
            .parse::<f64>()
            .is_ok_and(|p| p.to_bits() == v.to_bits())
    };
    if !restores(0) {
        return None;
    }
    // Largest k with restores(k): binary search (a non-monotone miss only costs compression, never correctness).
    let (mut lo, mut hi) = (0u32, 52u32);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if restores(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some((d as u32, f64::from_bits(v.to_bits() & !((1u64 << lo) - 1))))
}
impl ValueCodec for ElfXor {
    fn put(&mut self, w: &mut BitWriter, v: f64) {
        match elf_erase(v) {
            Some((d, e)) => {
                w.bit(true);
                w.bits(d as u64, 4);
                self.inner.put(w, e);
            }
            None => {
                w.bit(false);
                self.inner.put(w, v);
            }
        }
    }
    fn get(&mut self, r: &mut BitReader) -> Option<f64> {
        if r.bit()? {
            let d = r.bits(4)? as usize;
            let e = self.inner.get(r)?;
            format!("{e:.d$}").parse::<f64>().ok()
        } else {
            self.inner.get(r)
        }
    }
}
