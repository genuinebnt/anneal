//! Chimp: like Gorilla, but leading zeros are rounded to one of eight values (3 bits) and trailing zeros only count
//! when there are many. Chimp128 also searches the last 128 values for one that XORs to many trailing zeros.

use std::collections::HashMap;

use crate::bits::{BitReader, BitWriter};
use crate::values::ValueCodec;

const LEAD_ROUND: [u32; 8] = [0, 8, 12, 16, 18, 20, 22, 24];
/// Round leading zeros DOWN to a representable value; returns (3-bit code, rounded value).
fn round_lead(lz: u32) -> (u64, u32) {
    let i = LEAD_ROUND.iter().rposition(|&l| l <= lz).unwrap();
    (i as u64, LEAD_ROUND[i])
}
const NO_LEAD: u32 = 65;

pub(crate) struct Chimp {
    n: usize,
    prev: u64,
    stored_lead: u32,
}
impl Default for Chimp {
    fn default() -> Self {
        Chimp {
            n: 0,
            prev: 0,
            stored_lead: NO_LEAD,
        }
    }
}
impl ValueCodec for Chimp {
    fn put(&mut self, w: &mut BitWriter, v: f64) {
        let bits = v.to_bits();
        if self.n == 0 {
            w.bits(bits, 64);
        } else {
            let x = bits ^ self.prev;
            if x == 0 {
                w.bits(0b00, 2);
                self.stored_lead = NO_LEAD;
            } else {
                let (code, lr) = round_lead(x.leading_zeros());
                let tz = x.trailing_zeros();
                if tz > 6 {
                    let sig = 64 - lr - tz;
                    w.bits(0b01, 2);
                    w.bits(code, 3);
                    w.bits(sig as u64, 6);
                    w.bits(x >> tz, sig);
                    self.stored_lead = lr;
                } else if lr == self.stored_lead {
                    w.bits(0b10, 2);
                    w.bits(x, 64 - lr);
                } else {
                    w.bits(0b11, 2);
                    w.bits(code, 3);
                    w.bits(x, 64 - lr);
                    self.stored_lead = lr;
                }
            }
        }
        self.prev = bits;
        self.n += 1;
    }
    fn get(&mut self, r: &mut BitReader) -> Option<f64> {
        if self.n == 0 {
            self.prev = r.bits(64)?;
        } else {
            let x = match r.bits(2)? {
                0b00 => {
                    self.stored_lead = NO_LEAD;
                    0
                }
                0b01 => {
                    let lr = LEAD_ROUND[r.bits(3)? as usize];
                    let sig = r.bits(6)? as u32;
                    let tz = 64u32.checked_sub(lr + sig).filter(|_| sig > 0)?;
                    self.stored_lead = lr;
                    r.bits(sig)? << tz
                }
                0b10 => {
                    if self.stored_lead == NO_LEAD {
                        return None;
                    }
                    r.bits(64 - self.stored_lead)?
                }
                _ => {
                    self.stored_lead = LEAD_ROUND[r.bits(3)? as usize];
                    r.bits(64 - self.stored_lead)?
                }
            };
            self.prev ^= x;
        }
        self.n += 1;
        Some(f64::from_bits(self.prev))
    }
}

const RING: usize = 128;
const KEY_MASK: u64 = (1 << 14) - 1;
const TZ_THRESHOLD: u32 = 13; // 6 (Chimp) + 7 (index bits)

pub(crate) struct Chimp128 {
    n: usize,
    ring: [u64; RING],
    latest: HashMap<u64, usize>, // low 14 bits -> absolute index of the newest value with that key
    stored_lead: u32,
}
impl Default for Chimp128 {
    fn default() -> Self {
        Chimp128 {
            n: 0,
            ring: [0; RING],
            latest: HashMap::new(),
            stored_lead: NO_LEAD,
        }
    }
}
impl Chimp128 {
    fn push(&mut self, bits: u64) {
        self.ring[self.n % RING] = bits;
        self.latest.insert(bits & KEY_MASK, self.n);
        self.n += 1;
    }
}
impl ValueCodec for Chimp128 {
    fn put(&mut self, w: &mut BitWriter, v: f64) {
        let bits = v.to_bits();
        if self.n == 0 {
            w.bits(bits, 64);
            self.push(bits);
            return;
        }
        // Candidate: the newest earlier value sharing the low 14 bits (so XOR has >= 14 trailing zeros).
        let cand = self
            .latest
            .get(&(bits & KEY_MASK))
            .copied()
            .filter(|&j| self.n - j <= RING);
        if let Some(j) = cand {
            let x = bits ^ self.ring[j % RING];
            let off = (self.n - 1 - j) as u64;
            if x == 0 {
                w.bits(0b00, 2);
                w.bits(off, 7);
                self.stored_lead = NO_LEAD;
            } else {
                let (code, lr) = round_lead(x.leading_zeros());
                let tz = x.trailing_zeros();
                let sig = 64 - lr - tz;
                w.bits(0b01, 2);
                w.bits(off, 7);
                w.bits(code, 3);
                w.bits(sig as u64, 6);
                w.bits(x >> tz, sig);
                self.stored_lead = lr;
            }
        } else {
            let prev = self.ring[(self.n - 1) % RING];
            let x = bits ^ prev;
            debug_assert!(x != 0 && x.trailing_zeros() <= TZ_THRESHOLD);
            let (code, lr) = round_lead(x.leading_zeros());
            if lr == self.stored_lead {
                w.bits(0b10, 2);
                w.bits(x, 64 - lr);
            } else {
                w.bits(0b11, 2);
                w.bits(code, 3);
                w.bits(x, 64 - lr);
                self.stored_lead = lr;
            }
        }
        self.push(bits);
    }
    fn get(&mut self, r: &mut BitReader) -> Option<f64> {
        if self.n == 0 {
            let b = r.bits(64)?;
            self.push(b);
            return Some(f64::from_bits(b));
        }
        let at = |s: &Self, off: usize| (off < s.n).then(|| s.ring[(s.n - 1 - off) % RING]);
        let bits = match r.bits(2)? {
            0b00 => {
                self.stored_lead = NO_LEAD;
                at(self, r.bits(7)? as usize)?
            }
            0b01 => {
                let base = at(self, r.bits(7)? as usize)?;
                let lr = LEAD_ROUND[r.bits(3)? as usize];
                let sig = r.bits(6)? as u32;
                let tz = 64u32.checked_sub(lr + sig).filter(|_| sig > 0)?;
                self.stored_lead = lr;
                base ^ (r.bits(sig)? << tz)
            }
            0b10 => {
                if self.stored_lead == NO_LEAD {
                    return None;
                }
                at(self, 0)? ^ r.bits(64 - self.stored_lead)?
            }
            _ => {
                self.stored_lead = LEAD_ROUND[r.bits(3)? as usize];
                at(self, 0)? ^ r.bits(64 - self.stored_lead)?
            }
        };
        self.push(bits);
        Some(f64::from_bits(bits))
    }
}
