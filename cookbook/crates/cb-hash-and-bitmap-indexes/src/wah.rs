//! WAH-style compressed bitmaps on `u64` words. A literal word holds one 63-bit group; a fill word stands for a run of
//! identical all-0 or all-1 groups. AND, OR and NOT walk the compressed streams with two cursors, a whole fill at a time.

const GROUP: u64 = 63;
const MASK: u64 = (1 << 63) - 1; // a full literal group
const FILL: u64 = 1 << 63; // flag: this word is a fill
const ONE: u64 = 1 << 62; // fill value bit
const LEN: u64 = ONE - 1; // fill length (in groups)

#[derive(Clone, Debug, PartialEq)]
pub struct Wah {
    pub(crate) words: Vec<u64>,
    pub(crate) nbits: usize,
}

#[derive(Default)]
struct Builder {
    words: Vec<u64>,
}
impl Builder {
    fn push_fill(&mut self, value: bool, n: u64) {
        if n == 0 {
            return;
        }
        if let Some(last) = self.words.last_mut()
            && *last & FILL != 0
            && (*last & ONE != 0) == value
            && (*last & LEN) + n < LEN
        {
            *last += n; // extend the previous fill instead of emitting a new word
            return;
        }
        self.words.push(FILL | if value { ONE } else { 0 } | n);
    }
    fn push_group(&mut self, g: u64) {
        match g {
            0 => self.push_fill(false, 1),
            MASK => self.push_fill(true, 1),
            _ => self.words.push(g),
        }
    }
}

/// Walks a compressed bitmap as a sequence of runs of 63-bit groups: (group value, run length, is_fill).
struct Cursor<'a> {
    words: &'a [u64],
    i: usize,
    rem: u64, // groups left in a partially consumed fill (0 = untouched)
}
impl<'a> Cursor<'a> {
    fn new(w: &'a Wah) -> Self {
        Cursor {
            words: &w.words,
            i: 0,
            rem: 0,
        }
    }
    fn run(&self) -> Option<(u64, u64, bool)> {
        let w = *self.words.get(self.i)?;
        Some(if w & FILL != 0 {
            (
                if w & ONE != 0 { MASK } else { 0 },
                if self.rem > 0 { self.rem } else { w & LEN },
                true,
            )
        } else {
            (w, 1, false)
        })
    }
    fn skip(&mut self, n: u64) {
        let w = self.words[self.i];
        if w & FILL == 0 {
            self.i += 1;
            return;
        }
        let len = if self.rem > 0 { self.rem } else { w & LEN };
        if n == len {
            self.i += 1;
            self.rem = 0;
        } else {
            self.rem = len - n;
        }
    }
}

impl Wah {
    fn groups(nbits: usize) -> u64 {
        (nbits as u64).div_ceil(GROUP)
    }
    pub fn from_positions(pos: impl Iterator<Item = u32>, nbits: usize) -> Wah {
        let mut b = Builder::default();
        let mut next_group = 0u64; // first group not yet emitted
        let mut cur: Option<(u64, u64)> = None; // (group index, bits)
        let flush = |b: &mut Builder, cur: (u64, u64), next_group: &mut u64| {
            b.push_fill(false, cur.0 - *next_group);
            b.push_group(cur.1);
            *next_group = cur.0 + 1;
        };
        for p in pos {
            let (g, bit) = (p as u64 / GROUP, p as u64 % GROUP);
            match cur {
                Some((cg, bits)) if cg == g => cur = Some((cg, bits | 1 << bit)),
                Some(c) => {
                    flush(&mut b, c, &mut next_group);
                    cur = Some((g, 1 << bit));
                }
                None => cur = Some((g, 1 << bit)),
            }
        }
        if let Some(c) = cur {
            flush(&mut b, c, &mut next_group);
        }
        b.push_fill(false, Self::groups(nbits) - next_group);
        Wah {
            words: b.words,
            nbits,
        }
    }
    pub fn ones(nbits: usize) -> Wah {
        let mut b = Builder::default();
        b.push_fill(true, nbits as u64 / GROUP);
        if !(nbits as u64).is_multiple_of(GROUP) {
            b.push_group((1 << (nbits as u64 % GROUP)) - 1); // the padding bits of the last group stay 0
        }
        Wah {
            words: b.words,
            nbits,
        }
    }
    pub fn bytes(&self) -> usize {
        self.words.len() * 8
    }
    /// Combines two bitmaps run by run WITHOUT decompressing them.
    fn binary(&self, other: &Wah, f: impl Fn(u64, u64) -> u64) -> Wah {
        assert_eq!(self.nbits, other.nbits);
        let (mut a, mut b, mut out) = (Cursor::new(self), Cursor::new(other), Builder::default());
        while let (Some((va, la, fa)), Some((vb, lb, fb))) = (a.run(), b.run()) {
            let n = if fa && fb { la.min(lb) } else { 1 };
            let g = f(va, vb) & MASK;
            if fa && fb {
                out.push_fill(g == MASK, n); // two fills combine in O(1) regardless of how many groups they cover
            } else {
                out.push_group(g);
            }
            a.skip(n);
            b.skip(n);
        }
        Wah {
            words: out.words,
            nbits: self.nbits,
        }
    }
    pub fn and(&self, o: &Wah) -> Wah {
        self.binary(o, |x, y| x & y)
    }
    pub fn or(&self, o: &Wah) -> Wah {
        self.binary(o, |x, y| x | y)
    }
    pub fn and_not(&self, o: &Wah) -> Wah {
        self.binary(o, |x, y| x & !y)
    }
    pub fn not(&self) -> Wah {
        Wah::ones(self.nbits).and_not(self) // masked complement: padding bits stay zero
    }
    pub fn count_ones(&self) -> u64 {
        let mut c = Cursor::new(self);
        let mut total = 0;
        while let Some((v, n, fill)) = c.run() {
            total += if fill {
                n * v.count_ones() as u64
            } else {
                v.count_ones() as u64
            };
            c.skip(n);
        }
        total
    }
    pub fn positions(&self) -> Vec<u32> {
        let (mut c, mut g, mut out) = (Cursor::new(self), 0u64, Vec::new());
        while let Some((v, n, _)) = c.run() {
            for k in 0..n {
                let mut bits = v;
                while bits != 0 {
                    out.push(((g + k) * GROUP) as u32 + bits.trailing_zeros());
                    bits &= bits - 1;
                }
            }
            g += n;
            c.skip(n);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_bitmap_is_one_fill_word() {
        let w = Wah::from_positions([].into_iter(), 63 * 1000);
        assert_eq!(
            w.words.len(),
            1,
            "1000 all-zero groups collapse into one fill"
        );
        assert_eq!(w.count_ones(), 0);
    }

    #[test]
    fn and_of_two_long_fills_stays_compressed() {
        let n = 63 * 10_000;
        let all = Wah::ones(n);
        assert_eq!(all.and(&all).words.len(), 1);
        assert_eq!(all.and(&all).count_ones(), n as u64);
        assert_eq!(all.not().count_ones(), 0);
    }

    #[test]
    fn padding_bits_of_the_last_group_stay_zero() {
        let w = Wah::ones(70); // one full group and 7 bits of the next
        assert_eq!(w.count_ones(), 70);
        assert_eq!(w.not().positions(), Vec::<u32>::new());
    }
}
