//! Blocks and segments. A column is cut into blocks of 1024 values; each block is encoded on its own and carries a
//! ZONE MAP (min, max, nulls) and a validity bitmap. A segment scan skips a block, accepts it whole, or scans its
//! encoded form, and returns a selection vector of row ids.

use crate::chooser::{Stats, choose};
use crate::encodings::{Encoded, Kind};

pub(crate) const BLOCK: usize = 1024;

// ---------- blocks, zone maps, segments ----------
#[derive(Clone, Copy)]
pub(crate) enum Policy {
    Auto,
    Force(Kind),
}

pub(crate) struct Block {
    pub(crate) n: usize,
    min: i64, // zone map over VALID values; min > max means the block is all NULL
    max: i64,
    valid: Option<Vec<u64>>, // None = no nulls
    pub(crate) enc: Encoded,
}
impl Block {
    fn build(chunk: &[Option<i64>], policy: Policy) -> Block {
        let first_valid = chunk.iter().flatten().next().copied().unwrap_or(0);
        let mut prev = first_valid;
        // Null slots repeat the previous value so runs and deltas stay cheap.
        let dense: Vec<i64> = chunk
            .iter()
            .map(|v| {
                prev = v.unwrap_or(prev);
                prev
            })
            .collect();
        let valid_vals = chunk.iter().flatten();
        let (min, max) = valid_vals
            .clone()
            .fold((i64::MAX, i64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let has_null = chunk.iter().any(Option::is_none);
        let valid = has_null.then(|| {
            let mut bm = vec![0u64; chunk.len().div_ceil(64)];
            chunk
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_some())
                .for_each(|(i, _)| bm[i / 64] |= 1 << (i % 64));
            bm
        });
        let kind = match policy {
            Policy::Auto => choose(&Stats::of(&dense)),
            Policy::Force(k) => k,
        };
        Block {
            n: chunk.len(),
            min,
            max,
            valid,
            enc: Encoded::encode(kind, &dense),
        }
    }
    fn is_valid(&self, i: usize) -> bool {
        self.valid
            .as_ref()
            .is_none_or(|bm| bm[i / 64] >> (i % 64) & 1 == 1)
    }
    /// Zone-map test: false means NO row of the block can match.
    pub(crate) fn may_match(&self, lo: i64, hi: i64) -> bool {
        lo <= hi && self.min <= self.max && self.min <= hi && lo <= self.max
    }
    fn bytes(&self) -> usize {
        self.enc.bytes() + 16 + self.valid.as_ref().map_or(0, |v| 8 * v.len())
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct ScanStats {
    pub(crate) skipped: usize,
    pub(crate) accepted_whole: usize,
    pub(crate) scanned: usize,
}

pub(crate) struct Segment {
    pub(crate) blocks: Vec<Block>,
    rows: usize,
}
impl Segment {
    pub(crate) fn build(col: &[Option<i64>], policy: Policy) -> Segment {
        Segment {
            blocks: col.chunks(BLOCK).map(|c| Block::build(c, policy)).collect(),
            rows: col.len(),
        }
    }
    pub(crate) fn bytes(&self) -> usize {
        self.blocks.iter().map(Block::bytes).sum()
    }
    pub(crate) fn decode(&self) -> Vec<Option<i64>> {
        let mut out = Vec::with_capacity(self.rows);
        for b in &self.blocks {
            let dense = b.enc.decode();
            out.extend(
                dense
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| b.is_valid(i).then_some(v)),
            );
        }
        out
    }
    /// Selection vector of rows with `lo <= value <= hi` (NULLs never match).
    pub(crate) fn scan(&self, lo: i64, hi: i64) -> (Vec<u32>, ScanStats) {
        let (mut out, mut st) = (Vec::new(), ScanStats::default());
        for (bi, b) in self.blocks.iter().enumerate() {
            let base = (bi * BLOCK) as u32;
            if !b.may_match(lo, hi) {
                st.skipped += 1;
            } else if lo <= b.min && b.max <= hi {
                // Every valid value matches: no need to touch the data at all.
                st.accepted_whole += 1;
                out.extend((0..b.n).filter(|&i| b.is_valid(i)).map(|i| base + i as u32));
            } else {
                st.scanned += 1;
                let start = out.len();
                b.enc.scan(lo, hi, base, &mut out);
                if b.valid.is_some() {
                    let mut keep = out.split_off(start);
                    keep.retain(|&r| b.is_valid((r - base) as usize));
                    out.extend(keep);
                }
            }
        }
        (out, st)
    }
}

pub(crate) fn plain_scan(col: &[Option<i64>], lo: i64, hi: i64) -> Vec<u32> {
    col.iter()
        .enumerate()
        .filter(|(_, v)| v.is_some_and(|x| lo <= x && x <= hi))
        .map(|(i, _)| i as u32)
        .collect()
}

impl std::fmt::Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Policy::Auto => write!(f, "auto"),
            Policy::Force(k) => write!(f, "{k:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nulls_never_match_and_survive_a_round_trip() {
        let col = vec![Some(1), None, Some(3), None, Some(1)];
        let seg = Segment::build(&col, Policy::Auto);
        assert_eq!(seg.decode(), col);
        assert_eq!(seg.scan(i64::MIN, i64::MAX).0, vec![0, 2, 4]);
    }

    #[test]
    fn the_zone_map_skips_or_accepts_a_block_without_reading_it() {
        let col: Vec<Option<i64>> = (0..3 * BLOCK as i64).map(Some).collect();
        let seg = Segment::build(&col, Policy::Auto);
        let (sel, st) = seg.scan(BLOCK as i64, 2 * BLOCK as i64 - 1);
        assert_eq!(sel.len(), BLOCK);
        assert_eq!((st.skipped, st.accepted_whole, st.scanned), (2, 1, 0));
    }

    #[test]
    fn an_all_null_block_matches_nothing() {
        let b = Block::build(&[None, None], Policy::Auto);
        assert!(!b.may_match(i64::MIN, i64::MAX));
    }
}
