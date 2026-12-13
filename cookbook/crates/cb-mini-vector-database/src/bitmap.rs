//! A fixed-size set of row numbers. Filters become bitmaps, and a segment's tombstones are one.

/// A fixed-size set of row numbers.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Bitmap {
    len: usize,
    words: Vec<u64>,
}
impl Bitmap {
    pub(crate) fn empty(len: usize) -> Bitmap {
        Bitmap {
            len,
            words: vec![0; len.div_ceil(64)],
        }
    }
    pub(crate) fn full(len: usize) -> Bitmap {
        let mut b = Bitmap::empty(len);
        b.not_assign();
        b
    }
    pub(crate) fn set(&mut self, i: usize) {
        assert!(i < self.len);
        self.words[i / 64] |= 1 << (i % 64);
    }
    pub(crate) fn get(&self, i: usize) -> bool {
        i < self.len && self.words[i / 64] >> (i % 64) & 1 == 1
    }
    pub(crate) fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }
    pub(crate) fn and_assign(&mut self, o: &Bitmap) {
        self.words
            .iter_mut()
            .zip(&o.words)
            .for_each(|(a, b)| *a &= b);
    }
    pub(crate) fn or_assign(&mut self, o: &Bitmap) {
        self.words
            .iter_mut()
            .zip(&o.words)
            .for_each(|(a, b)| *a |= b);
    }
    pub(crate) fn andnot_assign(&mut self, o: &Bitmap) {
        self.words
            .iter_mut()
            .zip(&o.words)
            .for_each(|(a, b)| *a &= !b);
    }
    /// Complement within `len`: the bits past the end must stay zero or `count` would be wrong.
    pub(crate) fn not_assign(&mut self) {
        self.words.iter_mut().for_each(|w| *w = !*w);
        if !self.len.is_multiple_of(64) {
            *self.words.last_mut().unwrap() &= (1u64 << (self.len % 64)) - 1;
        }
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words.iter().enumerate().flat_map(|(wi, &w)| {
            let mut rest = w;
            std::iter::from_fn(move || {
                (rest != 0).then(|| {
                    let bit = rest.trailing_zeros() as usize;
                    rest &= rest - 1;
                    wi * 64 + bit
                })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_never_sets_bits_past_the_end() {
        let mut b = Bitmap::empty(70);
        b.set(3);
        b.not_assign();
        assert_eq!(b.count(), 69, "the unused bits of the last word stay clear");
        assert!(!b.get(3) && b.get(69));
    }

    #[test]
    fn set_operations_and_iteration() {
        let (mut a, mut b) = (Bitmap::empty(130), Bitmap::empty(130));
        for i in [1, 64, 129] {
            a.set(i);
        }
        for i in [64, 100] {
            b.set(i);
        }
        let mut and = a.clone();
        and.and_assign(&b);
        assert_eq!(and.iter().collect::<Vec<_>>(), [64]);
        let mut or = a.clone();
        or.or_assign(&b);
        assert_eq!(or.iter().collect::<Vec<_>>(), [1, 64, 100, 129]);
        a.andnot_assign(&b);
        assert_eq!(a.iter().collect::<Vec<_>>(), [1, 129]);
        assert_eq!(Bitmap::full(130).count(), 130);
    }
}
