//! The heuristic chooser: one pass of statistics (runs, distinct values, min and max, delta widths), then the exact
//! size formula of every encoding. It never encodes all six, and the checks prove its estimate equals the real size.

use crate::bitpack::{bits_needed, packed_bytes, zigzag};
use crate::encodings::{ALL, Kind, deltas};

pub(crate) struct Stats {
    n: usize,
    runs: usize,
    distinct: usize,
    min: i64,
    max: i64,
    delta_w: u32,
    delta2_w: u32,
}
impl Stats {
    pub(crate) fn of(vals: &[i64]) -> Stats {
        let mut sorted = vals.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let d = deltas(vals);
        let max_zz = |it: &mut dyn Iterator<Item = i64>| it.map(zigzag).max().unwrap_or(0);
        let dd_max = max_zz(&mut d.windows(2).map(|w| w[1].wrapping_sub(w[0])));
        Stats {
            n: vals.len(),
            runs: vals.windows(2).filter(|w| w[0] != w[1]).count() + usize::from(!vals.is_empty()),
            distinct: sorted.len(),
            min: vals.iter().copied().min().unwrap_or(0),
            max: vals.iter().copied().max().unwrap_or(0),
            delta_w: bits_needed(max_zz(&mut d.iter().copied())),
            delta2_w: bits_needed(dd_max),
        }
    }
    /// Exact encoded size of `kind` for these statistics (mirrors `Encoded::bytes`).
    pub(crate) fn estimate(&self, kind: Kind) -> usize {
        match kind {
            Kind::Plain => 8 * self.n,
            Kind::Rle => 12 * self.runs,
            Kind::Dict => {
                8 * self.distinct
                    + packed_bytes(self.n, bits_needed(self.distinct.saturating_sub(1) as u64))
            }
            Kind::For => {
                8 + packed_bytes(self.n, bits_needed(self.max.wrapping_sub(self.min) as u64))
            }
            Kind::Delta => 8 + packed_bytes(self.n.saturating_sub(1), self.delta_w),
            Kind::Delta2 => 16 + packed_bytes(self.n.saturating_sub(2), self.delta2_w),
        }
    }
}
/// Smallest estimated size wins; ties go to the earlier (simpler, faster to decode) kind in `ALL`.
pub(crate) fn choose(st: &Stats) -> Kind {
    *ALL.iter().min_by_key(|&&k| st.estimate(k)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_constant_ties_dict_and_for_and_the_earlier_kind_wins() {
        let st = Stats::of(&[7; 1000]);
        assert_eq!((st.estimate(Kind::Dict), st.estimate(Kind::For)), (9, 9));
        assert_eq!(choose(&st), Kind::Dict);
    }

    #[test]
    fn two_long_runs_of_far_apart_values_pick_rle() {
        let vals: Vec<i64> = (0..1000)
            .map(|i| if i < 500 { 0 } else { 1 << 40 })
            .collect();
        assert_eq!(choose(&Stats::of(&vals)), Kind::Rle);
    }

    #[test]
    fn sorted_ids_with_small_gaps_pick_a_delta() {
        let ids: Vec<i64> = (0..1000).map(|i| 1_000_000 + i * 3 + i % 2).collect();
        assert!(matches!(
            choose(&Stats::of(&ids)),
            Kind::Delta | Kind::Delta2
        ));
    }
}
