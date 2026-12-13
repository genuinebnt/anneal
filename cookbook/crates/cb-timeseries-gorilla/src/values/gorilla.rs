//! Gorilla XOR: XOR each value with the previous one. Equal values cost one bit; otherwise the meaningful bits go out
//! inside a (leading, trailing) zero window, reused when it still fits.

use crate::bits::{BitReader, BitWriter};
use crate::values::ValueCodec;

#[derive(Default)]
pub(crate) struct GorillaXor {
    n: usize,
    prev: u64,
    window: Option<(u32, u32)>, // (leading, trailing) of the last explicit window
}
impl ValueCodec for GorillaXor {
    fn put(&mut self, w: &mut BitWriter, v: f64) {
        let bits = v.to_bits();
        if self.n == 0 {
            w.bits(bits, 64);
        } else {
            let x = bits ^ self.prev;
            if x == 0 {
                w.bit(false);
            } else {
                w.bit(true);
                let lz = x.leading_zeros().min(31); // 5 bits can hold at most 31
                let tz = x.trailing_zeros();
                match self.window {
                    Some((wl, wt)) if lz >= wl && tz >= wt => {
                        w.bit(false);
                        w.bits(x >> wt, 64 - wl - wt);
                    }
                    _ => {
                        w.bit(true);
                        let len = 64 - lz - tz;
                        w.bits(lz as u64, 5);
                        w.bits(len as u64, 6); // 64 wraps to 0, decoded back to 64
                        w.bits(x >> tz, len);
                        self.window = Some((lz, tz));
                    }
                }
            }
        }
        self.prev = bits;
        self.n += 1;
    }
    fn get(&mut self, r: &mut BitReader) -> Option<f64> {
        if self.n == 0 {
            self.prev = r.bits(64)?;
        } else if r.bit()? {
            let (lz, tz);
            if !r.bit()? {
                (lz, tz) = self.window?;
            } else {
                lz = r.bits(5)? as u32;
                let mut len = r.bits(6)? as u32;
                if len == 0 {
                    len = 64;
                }
                tz = 64u32.checked_sub(lz + len)?;
                self.window = Some((lz, tz));
            }
            let len = 64 - lz - tz;
            self.prev ^= r.bits(len)? << tz;
        }
        self.n += 1;
        Some(f64::from_bits(self.prev))
    }
}
