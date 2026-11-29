//! Ids and clocks for replication: replica ids, dots, version vectors and the helpers that compare and join them, the
//! error type of the snapshot reader, and the seeded generator.

use std::collections::BTreeMap;

pub(crate) type Rep = u32;
/// A dot: (replica, per-replica sequence). Also used as item id and node id.
pub(crate) type Id = (Rep, u64);
pub(crate) const ROOT: Id = (u32::MAX, 0);
pub(crate) type Vv = BTreeMap<Rep, u64>;
pub(crate) type Res<T> = Result<T, String>;

pub(crate) fn vget(v: &Vv, r: Rep) -> u64 {
    v.get(&r).copied().unwrap_or(0)
}
pub(crate) fn vle(a: &Vv, b: &Vv) -> bool {
    a.iter().all(|(r, s)| *s <= vget(b, *r))
}
pub(crate) fn vmax(a: &mut Vv, b: &Vv) {
    for (r, s) in b {
        let e = a.entry(*r).or_default();
        *e = (*e).max(*s);
    }
}

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    pub(crate) fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_version_vectors_takes_the_maximum_per_replica() {
        let mut a: Vv = [(1, 4), (2, 1)].into();
        let b: Vv = [(2, 3), (3, 2)].into();
        assert!(!vle(&a, &b) && !vle(&b, &a), "concurrent");
        vmax(&mut a, &b);
        assert_eq!(a, [(1, 4), (2, 3), (3, 2)].into());
        assert!(vle(&b, &a));
        assert_eq!(vget(&a, 9), 0);
    }

    #[test]
    fn the_generator_is_seeded_and_bounded() {
        let (mut a, mut b) = (Rng::new(5), Rng::new(5));
        assert!((0..50).all(|_| a.next() == b.next()));
        assert!((0..500).all(|_| a.below(3) < 3));
        assert_eq!(a.below(0), 0, "an empty range does not divide by zero");
    }
}
