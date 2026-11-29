//! The independent reference for soft float: a table of every finite value of a layout, and rounding by searching it.
//! It shares no code with `round_pack`.

use crate::layout::{Class, Layout, decode, value};
use crate::soft::{Mode, make};

/// Reference rounding with no shared code: table of every finite magnitude (code order == value order),
/// binary-search the neighbours of |x|, choose by mode. `inf_sentinel` stands in for "the value after max".
pub(crate) struct RefTable {
    l: Layout,
    mags: Vec<f64>, // index == code, last entry is the sentinel for infinity
}

impl RefTable {
    pub(crate) fn new(l: Layout) -> RefTable {
        let mut mags: Vec<f64> = (0..l.inf_code()).map(|c| value(l, c)).collect();
        let max = *mags.last().unwrap();
        let ulp = max - mags[mags.len() - 2];
        mags.push(max + ulp); // 2^(emax+1): the value an overflow would "round to" for tie purposes
        RefTable { l, mags }
    }
    pub(crate) fn round(&self, x: f64, mode: Mode) -> u64 {
        let l = self.l;
        let sign = x.is_sign_negative();
        let a = x.abs();
        let max_finite = l.inf_code() - 1;
        let pos = self.mags.partition_point(|&v| v <= a); // number of table values <= a
        let lo = (pos - 1).min(max_finite as usize);
        if self.mags[lo] == a {
            return make(l, sign, lo as u64);
        }
        let hi = lo + 1; // hi may be the infinity code
        let beyond = a >= self.mags[hi];
        let (dl, dh) = (a - self.mags[lo], self.mags[hi] - a);
        let pick_hi = match mode {
            Mode::TowardZero => false,
            Mode::Up => !sign,
            Mode::Down => sign,
            Mode::NearestAway => beyond || dh <= dl,
            Mode::NearestEven => beyond || dh < dl || (dh == dl && lo % 2 == 1),
        };
        make(l, sign, if pick_hi { hi as u64 } else { lo as u64 })
    }
}

pub(crate) fn same_code(l: Layout, got: u64, want: u64) -> bool {
    got == want || (decode(l, got).class == Class::Nan && decode(l, want).class == Class::Nan)
}
