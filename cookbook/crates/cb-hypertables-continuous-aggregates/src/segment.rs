//! The compressed segment of a chunk: the rows of one device (SEGMENT-BY), sorted by time (ORDER-BY), with delta and
//! varint timestamps, XOR and varint values, and min/max metadata that lets a scan skip it without decoding.

use crate::rows::Row;

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn get_varint(b: &[u8], pos: &mut usize) -> u64 {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let byte = b[*pos];
        *pos += 1;
        v |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return v;
        }
        shift += 7;
    }
}
#[derive(Clone)]
pub(crate) struct Segment {
    pub(crate) dev: u32,
    pub(crate) mint: i64,
    pub(crate) maxt: i64,
    pub(crate) n: usize,
    ts_col: Vec<u8>,  // first ts (zigzag varint) then non-negative deltas
    val_col: Vec<u8>, // per value: 0 (same) or trailing_zeros+1 then varint of the XOR with the previous value, shifted
}
impl Segment {
    pub(crate) fn encode(dev: u32, sorted: &[(i64, u64)]) -> Segment {
        let (mut ts_col, mut val_col) = (vec![], vec![]);
        let (mut pt, mut pv) = (0i64, 0u64);
        for (i, &(t, v)) in sorted.iter().enumerate() {
            if i == 0 {
                put_varint(&mut ts_col, ((t << 1) ^ (t >> 63)) as u64);
            } else {
                put_varint(&mut ts_col, (t - pt) as u64);
            }
            let x = v ^ pv;
            if x == 0 {
                val_col.push(0);
            } else {
                // trailing zeros are shifted away (decimal-ish floats have many), so the varint stays short
                val_col.push(x.trailing_zeros() as u8 + 1);
                put_varint(&mut val_col, x >> x.trailing_zeros());
            }
            (pt, pv) = (t, v);
        }
        Segment {
            dev,
            mint: sorted[0].0,
            maxt: sorted[sorted.len() - 1].0,
            n: sorted.len(),
            ts_col,
            val_col,
        }
    }
    pub(crate) fn decode(&self) -> Vec<Row> {
        let (mut tp, mut vp) = (0, 0);
        let (mut t, mut v) = (0i64, 0u64);
        (0..self.n)
            .map(|i| {
                let d = get_varint(&self.ts_col, &mut tp);
                t = if i == 0 {
                    ((d >> 1) as i64) ^ -((d & 1) as i64)
                } else {
                    t + d as i64
                };
                let c = self.val_col[vp];
                vp += 1;
                if c != 0 {
                    v ^= get_varint(&self.val_col, &mut vp) << (c - 1);
                }
                Row {
                    ts: t,
                    dev: self.dev,
                    bits: v,
                }
            })
            .collect()
    }
    pub(crate) fn bytes(&self) -> usize {
        self.ts_col.len() + self.val_col.len() + 24 // + per-segment metadata (dev, min, max, n)
    }
}
pub(crate) const SEGMENT_ROWS: usize = 64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_round_trip_at_the_byte_boundaries() {
        for v in [0, 127, 128, 16_383, 16_384, u64::MAX] {
            let mut b = vec![];
            put_varint(&mut b, v);
            let mut pos = 0;
            assert_eq!((get_varint(&b, &mut pos), pos), (v, b.len()));
        }
    }

    #[test]
    fn a_segment_decodes_to_its_rows_and_repeats_cost_one_byte() {
        let pts: Vec<(i64, u64)> = (0..10).map(|i| (-50 + i * 10, 2.5f64.to_bits())).collect();
        let s = Segment::encode(4, &pts);
        assert_eq!((s.mint, s.maxt, s.n), (-50, 40, 10));
        assert_eq!(
            s.val_col.iter().skip(1).filter(|&&b| b == 0).count(),
            9,
            "equal values are one 0 byte each"
        );
        let rows = s.decode();
        assert!(
            rows.iter()
                .zip(&pts)
                .all(|(r, p)| (r.ts, r.dev, r.bits) == (p.0, 4, p.1))
        );
    }
}
