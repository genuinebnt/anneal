//! Seeded randomness for the checks: a xorshift generator and random trees of a given size, balanced or skewed,
//! with repeated or all-different values.

use crate::corpus::tree::{T, node};

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub(crate) fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

/// Random shape with exactly `n` nodes. `bal` biases the split towards the middle (near-balanced trees); otherwise any split (often skewed).
pub(crate) fn rand_tree(r: &mut Rng, n: usize, lo: i32, hi: i32, bal: bool) -> T {
    if n == 0 {
        return None;
    }
    let l = if bal {
        ((n - 1) / 2 + r.range(2)).min(n - 1)
    } else {
        r.range(n)
    };
    let val = r.int(lo, hi);
    let left = rand_tree(r, l, lo, hi, bal);
    let right = rand_tree(r, n - 1 - l, lo, hi, bal);
    node(val, left, right)
}

fn relabel(t: &mut T, it: &mut std::vec::IntoIter<i32>) {
    if let Some(n) = t {
        n.val = it.next().unwrap();
        relabel(&mut n.left, it);
        relabel(&mut n.right, it);
    }
}

/// Random tree whose values are all DIFFERENT (needed for LCA / traversal reconstruction), shuffled, negatives included.
pub(crate) fn unique_tree(r: &mut Rng, n: usize) -> T {
    let mut t = rt(r, n, 0, 0);
    let mut vals: Vec<i32> = (0..n as i32).map(|x| x * 3 - 10).collect();
    for i in (1..vals.len()).rev() {
        vals.swap(i, r.range(i + 1));
    }
    relabel(&mut t, &mut vals.into_iter());
    t
}

/// random tree with a randomly chosen shape bias
pub(crate) fn rt(r: &mut Rng, n: usize, lo: i32, hi: i32) -> T {
    let b = r.range(2) == 0;
    rand_tree(r, n, lo, hi, b)
}

pub(crate) fn set_nth(t: &mut T, k: &mut usize, v: i32) -> bool {
    match t {
        None => false,
        Some(n) => {
            if *k == 0 {
                n.val = v;
                return true;
            }
            *k -= 1;
            set_nth(&mut n.left, k, v) || set_nth(&mut n.right, k, v)
        }
    }
}
