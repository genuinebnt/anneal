//! The six encodings: PLAIN, RLE, DICT (a sorted, order-preserving dictionary with bit-packed codes), FOR (frame of
//! reference), DELTA and DELTA2 (delta of delta). Each decodes exactly, for the full i64 range. `scan` answers
//! `lo <= v <= hi` on the encoded form: per run for RLE, on codes for DICT and FOR, on a running sum for the deltas.

use crate::bitpack::{Packed, unzigzag, zigzag};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Plain,
    Rle,
    Dict,
    For,
    Delta,
    Delta2,
}
pub(crate) const ALL: [Kind; 6] = [
    Kind::Plain,
    Kind::Rle,
    Kind::Dict,
    Kind::For,
    Kind::Delta,
    Kind::Delta2,
];

#[derive(Clone, Debug)]
pub(crate) enum Encoded {
    Plain(Vec<i64>),
    Rle {
        vals: Vec<i64>,
        lens: Vec<u32>,
    },
    Dict {
        dict: Vec<i64>,
        codes: Packed,
    },
    For {
        base: i64,
        offs: Packed,
    },
    Delta {
        n: usize,
        first: i64,
        d: Packed,
    },
    Delta2 {
        n: usize,
        first: i64,
        d0: i64,
        dd: Packed,
    },
}

pub(crate) fn deltas(vals: &[i64]) -> Vec<i64> {
    vals.windows(2).map(|w| w[1].wrapping_sub(w[0])).collect()
}

impl Encoded {
    pub(crate) fn encode(kind: Kind, vals: &[i64]) -> Encoded {
        match kind {
            Kind::Plain => Encoded::Plain(vals.to_vec()),
            Kind::Rle => {
                let (mut v, mut l): (Vec<i64>, Vec<u32>) = (vec![], vec![]);
                for &x in vals {
                    if v.last() == Some(&x) {
                        *l.last_mut().unwrap() += 1;
                    } else {
                        v.push(x);
                        l.push(1);
                    }
                }
                Encoded::Rle { vals: v, lens: l }
            }
            Kind::Dict => {
                let mut dict = vals.to_vec();
                dict.sort_unstable();
                dict.dedup();
                let codes: Vec<u64> = vals
                    .iter()
                    .map(|v| dict.binary_search(v).unwrap() as u64)
                    .collect();
                Encoded::Dict {
                    dict,
                    codes: Packed::pack(&codes),
                }
            }
            Kind::For => {
                let base = vals.iter().copied().min().unwrap_or(0);
                let offs: Vec<u64> = vals.iter().map(|v| v.wrapping_sub(base) as u64).collect();
                Encoded::For {
                    base,
                    offs: Packed::pack(&offs),
                }
            }
            Kind::Delta => {
                let zz: Vec<u64> = deltas(vals).into_iter().map(zigzag).collect();
                Encoded::Delta {
                    n: vals.len(),
                    first: vals.first().copied().unwrap_or(0),
                    d: Packed::pack(&zz),
                }
            }
            Kind::Delta2 => {
                let d = deltas(vals);
                let zz: Vec<u64> = d
                    .windows(2)
                    .map(|w| zigzag(w[1].wrapping_sub(w[0])))
                    .collect();
                Encoded::Delta2 {
                    n: vals.len(),
                    first: vals.first().copied().unwrap_or(0),
                    d0: d.first().copied().unwrap_or(0),
                    dd: Packed::pack(&zz),
                }
            }
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Encoded::Plain(v) => v.len(),
            Encoded::Rle { lens, .. } => lens.iter().map(|&l| l as usize).sum(),
            Encoded::Dict { codes, .. } => codes.len,
            Encoded::For { offs, .. } => offs.len,
            Encoded::Delta { n, .. } | Encoded::Delta2 { n, .. } => *n,
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        match self {
            Encoded::Plain(v) => 8 * v.len(),
            Encoded::Rle { vals, .. } => 12 * vals.len(),
            Encoded::Dict { dict, codes } => 8 * dict.len() + codes.bytes(),
            Encoded::For { offs, .. } => 8 + offs.bytes(),
            Encoded::Delta { d, .. } => 8 + d.bytes(),
            Encoded::Delta2 { dd, .. } => 16 + dd.bytes(),
        }
    }

    /// Visits (row, value) for the two delta encodings by integrating differences on the fly (no allocation).
    fn walk(&self, mut f: impl FnMut(usize, i64)) {
        match self {
            Encoded::Delta { n, first, d } => {
                if *n == 0 {
                    return;
                }
                let mut prev = *first;
                f(0, prev);
                for i in 0..d.len {
                    prev = prev.wrapping_add(unzigzag(d.get(i)));
                    f(i + 1, prev);
                }
            }
            Encoded::Delta2 { n, first, d0, dd } => {
                if *n == 0 {
                    return;
                }
                f(0, *first);
                if *n == 1 {
                    return;
                }
                let mut prev = first.wrapping_add(*d0);
                f(1, prev);
                let mut delta = *d0;
                for i in 0..dd.len {
                    delta = delta.wrapping_add(unzigzag(dd.get(i)));
                    prev = prev.wrapping_add(delta);
                    f(i + 2, prev);
                }
            }
            _ => unreachable!("walk is for delta encodings"),
        }
    }

    pub(crate) fn decode(&self) -> Vec<i64> {
        match self {
            Encoded::Plain(v) => v.clone(),
            Encoded::Rle { vals, lens } => vals
                .iter()
                .zip(lens)
                .flat_map(|(&v, &l)| std::iter::repeat_n(v, l as usize))
                .collect(),
            Encoded::Dict { dict, codes } => (0..codes.len)
                .map(|i| dict[codes.get(i) as usize])
                .collect(),
            Encoded::For { base, offs } => (0..offs.len)
                .map(|i| base.wrapping_add(offs.get(i) as i64))
                .collect(),
            Encoded::Delta { .. } | Encoded::Delta2 { .. } => {
                let mut out = Vec::with_capacity(self.len());
                self.walk(|_, v| out.push(v));
                out
            }
        }
    }

    /// Appends the row ids (offset by `base`) whose value lies in `lo..=hi`, WITHOUT decoding to a value vector.
    pub(crate) fn scan(&self, lo: i64, hi: i64, base: u32, out: &mut Vec<u32>) {
        if lo > hi {
            return;
        }
        match self {
            Encoded::Plain(v) => {
                for (i, &x) in v.iter().enumerate() {
                    if lo <= x && x <= hi {
                        out.push(base + i as u32);
                    }
                }
            }
            // Run-level filtering: one comparison decides a whole run.
            Encoded::Rle { vals, lens } => {
                let mut pos = base;
                for (&v, &l) in vals.iter().zip(lens) {
                    if lo <= v && v <= hi {
                        out.extend(pos..pos + l);
                    }
                    pos += l;
                }
            }
            // Order-preserving dictionary: rewrite the predicate into code space once, compare codes only.
            Encoded::Dict { dict, codes } => {
                let clo = dict.partition_point(|&x| x < lo);
                let chi = dict.partition_point(|&x| x <= hi); // exclusive
                if clo < chi {
                    codes.scan_range(clo as u64, chi as u64 - 1, base, out);
                }
            }
            // FOR: shift the predicate by the frame base (i128 avoids overflow), clamp to the offset domain.
            Encoded::For { base: fb, offs } => {
                let (olo, ohi) = (lo as i128 - *fb as i128, hi as i128 - *fb as i128);
                if ohi >= 0 {
                    offs.scan_range(
                        olo.max(0) as u64,
                        ohi.min(u64::MAX as i128) as u64,
                        base,
                        out,
                    );
                }
            }
            Encoded::Delta { .. } | Encoded::Delta2 { .. } => {
                self.walk(|i, v| {
                    if lo <= v && v <= hi {
                        out.push(base + i as u32);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_selects_a_whole_run_with_one_comparison() {
        let vals = [5i64, 5, 5, 9, 9, 5];
        let enc = Encoded::encode(Kind::Rle, &vals);
        assert!(matches!(&enc, Encoded::Rle { vals, .. } if vals.len() == 3));
        let mut out = vec![];
        enc.scan(5, 5, 100, &mut out);
        assert_eq!(out, vec![100, 101, 102, 105]);
    }

    #[test]
    fn a_steady_tick_has_zero_width_second_differences() {
        let ts: Vec<i64> = (0..500).map(|i| 1_700_000_000_000 + i * 1000).collect();
        let enc = Encoded::encode(Kind::Delta2, &ts);
        assert!(matches!(&enc, Encoded::Delta2 { dd, .. } if dd.width == 0));
        assert_eq!(enc.bytes(), 16 + 1);
        assert_eq!(enc.decode(), ts);
    }

    #[test]
    fn dict_and_for_answer_ranges_without_decoding() {
        let vals = [40i64, -3, 17, 40, 8];
        for kind in [Kind::Dict, Kind::For] {
            let mut out = vec![];
            Encoded::encode(kind, &vals).scan(0, 20, 0, &mut out);
            assert_eq!(out, vec![2, 4], "{kind:?}");
        }
    }
}
