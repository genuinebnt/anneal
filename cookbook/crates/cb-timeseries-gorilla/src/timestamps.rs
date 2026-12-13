//! Timestamps as delta-of-delta. A perfectly regular series costs one bit per sample; bigger jumps take one of four
//! prefix-coded buckets. All arithmetic wraps, so any i64 sequence round-trips, sorted or not.

use crate::bits::{BitReader, BitWriter};

#[derive(Default)]
pub(crate) struct TsState {
    n: usize,
    pub(crate) prev_ts: i64,
    prev_delta: i64,
}
impl TsState {
    pub(crate) fn put(&mut self, w: &mut BitWriter, ts: i64) {
        if self.n == 0 {
            w.bits(ts as u64, 64);
        } else {
            let delta = ts.wrapping_sub(self.prev_ts);
            let dod = delta.wrapping_sub(self.prev_delta);
            match dod {
                0 => w.bit(false),
                -63..=64 => {
                    w.bits(0b10, 2);
                    w.bits((dod + 63) as u64, 7);
                }
                -255..=256 => {
                    w.bits(0b110, 3);
                    w.bits((dod + 255) as u64, 9);
                }
                -2047..=2048 => {
                    w.bits(0b1110, 4);
                    w.bits((dod + 2047) as u64, 12);
                }
                _ => {
                    w.bits(0b1111, 4);
                    w.bits(dod as u64, 64);
                }
            }
            self.prev_delta = delta;
        }
        self.prev_ts = ts;
        self.n += 1;
    }
    pub(crate) fn get(&mut self, r: &mut BitReader) -> Option<i64> {
        if self.n == 0 {
            self.prev_ts = r.bits(64)? as i64;
        } else {
            let mut ones = 0;
            while ones < 4 && r.bit()? {
                ones += 1;
            }
            let dod = match ones {
                0 => 0,
                1 => r.bits(7)? as i64 - 63,
                2 => r.bits(9)? as i64 - 255,
                3 => r.bits(12)? as i64 - 2047,
                _ => r.bits(64)? as i64,
            };
            self.prev_delta = self.prev_delta.wrapping_add(dod);
            self.prev_ts = self.prev_ts.wrapping_add(self.prev_delta);
        }
        self.n += 1;
        Some(self.prev_ts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::BitReader;

    fn round_trip(ts: &[i64]) -> (Vec<i64>, usize) {
        let (mut w, mut s) = (BitWriter::default(), TsState::default());
        ts.iter().for_each(|&t| s.put(&mut w, t));
        let (mut r, mut s) = (BitReader::new(&w.buf), TsState::default());
        (ts.iter().map(|_| s.get(&mut r).unwrap()).collect(), w.nbits)
    }

    #[test]
    fn a_regular_series_costs_one_bit_per_timestamp_after_the_second() {
        let ts: Vec<i64> = (0..100).map(|i| 1_000 + 60 * i).collect();
        let (got, bits) = round_trip(&ts);
        assert_eq!(got, ts);
        // 64 raw bits, then the first delta (dod = 60: 9 bits), then 98 one-bit zeros
        assert_eq!(bits, 64 + 9 + 98);
    }

    #[test]
    fn wrapping_makes_extreme_jumps_round_trip() {
        let ts = [i64::MAX, i64::MIN, 0, i64::MAX, -1];
        assert_eq!(round_trip(&ts).0, ts);
    }
}
