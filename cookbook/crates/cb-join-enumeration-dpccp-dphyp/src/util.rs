//! Small tools every stage uses: a seeded xorshift generator, relative float equality, and bitmask sets of relations
//! (iterate the bits, all subsets in ascending order, the prefix sets B_i that make DPccp duplicate-free).

pub(crate) const INF: f64 = f64::INFINITY;

/// The seeded generator the checks draw from. The demo threads ONE generator through several checks in a fixed order,
/// so the binary needs to hold it: that is the only reason it is public.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n.max(1)
    }
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Costs come from different summation orders, so equality is relative.
pub(crate) fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-300)
}

pub(crate) fn bits(mut m: u32) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        if m == 0 {
            None
        } else {
            let b = m.trailing_zeros();
            m &= m - 1;
            Some(b)
        }
    })
}

/// All non-empty subsets of `n` in ASCENDING numeric order. The `(s-1) & n` trick yields them descending; DPccp/DPhyp need
/// ascending so that a smaller (sub)graph is always emitted before any larger graph that is built from it.
pub(crate) fn subsets(n: u32) -> Vec<u32> {
    let mut v = Vec::new();
    let mut s = n;
    while s != 0 {
        v.push(s);
        s = (s - 1) & n;
    }
    v.reverse();
    v
}

/// B_i = {R_0 .. R_i}: the nodes "smaller or equal" to i. Excluding them is what makes DPccp duplicate-free.
pub(crate) fn bset(i: u32) -> u32 {
    if i >= 31 {
        u32::MAX
    } else {
        (1u32 << (i + 1)) - 1
    }
}

/// B_min(S): all nodes up to and including the lowest node of S.
pub(crate) fn bmin(s: u32) -> u32 {
    bset(s.trailing_zeros())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsets_come_out_in_ascending_order() {
        assert_eq!(
            subsets(0b1011),
            vec![0b0001, 0b0010, 0b0011, 0b1000, 0b1001, 0b1010, 0b1011]
        );
        assert!(subsets(0).is_empty());
        assert_eq!(bits(0b10100).collect::<Vec<_>>(), vec![2, 4]);
    }

    #[test]
    fn b_sets_hold_every_node_up_to_the_lowest() {
        assert_eq!(bset(0), 0b1);
        assert_eq!(bset(3), 0b1111);
        assert_eq!(bset(31), u32::MAX);
        assert_eq!(bmin(0b10100), 0b111);
    }
}
