//! Part 5: two-way merge variants. Galloping (Timsort's trick for block-shaped input), a branchless merge, and merge
//! path: split the output by anti-diagonals so p threads merge independent slices and give the same bytes as one thread.

use std::cell::Cell;

pub(crate) fn linear_merge_count(a: &[u32], b: &[u32]) -> (Vec<u32>, u64) {
    let (mut i, mut j, mut c) = (0, 0, 0u64);
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < a.len() && j < b.len() {
        c += 1;
        if b[j] < a[i] {
            out.push(b[j]);
            j += 1;
        } else {
            out.push(a[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    (out, c)
}

/// Number of leading elements of `s` for which `pred` holds (pred monotone: true..true false..false),
/// found by exponential probing then binary search: O(log answer) instead of O(answer).
fn gallop_count(s: &[u32], pred: impl Fn(u32) -> bool, c: &Cell<u64>) -> usize {
    let test = |x: u32| {
        c.set(c.get() + 1);
        pred(x)
    };
    let (mut lo, mut hi) = (0usize, 1usize);
    while hi <= s.len() && test(s[hi - 1]) {
        lo = hi;
        hi *= 2;
    }
    let upper = if hi <= s.len() { hi - 1 } else { s.len() };
    let (mut l, mut h) = (lo, upper);
    while l < h {
        let mid = (l + h) / 2;
        if test(s[mid]) {
            l = mid + 1;
        } else {
            h = mid;
        }
    }
    l
}

const MIN_GALLOP: u32 = 7;

/// Timsort-style merge: after MIN_GALLOP consecutive wins by one side, switch to galloping that side in bulk.
pub fn gallop_merge(a: &[u32], b: &[u32]) -> (Vec<u32>, u64) {
    let c = Cell::new(0u64);
    let (mut i, mut j) = (0, 0);
    let (mut wa, mut wb) = (0u32, 0u32);
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < a.len() && j < b.len() {
        c.set(c.get() + 1);
        if b[j] < a[i] {
            out.push(b[j]);
            j += 1;
            wb += 1;
            wa = 0;
        } else {
            out.push(a[i]);
            i += 1;
            wa += 1;
            wb = 0;
        }
        if i >= a.len() || j >= b.len() {
            break;
        }
        if wa >= MIN_GALLOP {
            let bj = b[j];
            let n = gallop_count(&a[i..], |x| x <= bj, &c); // a-elements that precede b[j] (ties: a first = stable)
            out.extend_from_slice(&a[i..i + n]);
            i += n;
            wa = 0;
        } else if wb >= MIN_GALLOP {
            let ai = a[i];
            let n = gallop_count(&b[j..], |x| x < ai, &c);
            out.extend_from_slice(&b[j..j + n]);
            j += n;
            wb = 0;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    (out, c.get())
}

/// Branch-free merge using +infinity sentinels (keys must be < u32::MAX): the only data-dependent choice is a
/// `bool as usize`, which compiles to setcc/cmov, so random data causes no branch mispredictions.
pub(crate) fn merge_branchless(a: &[u32], b: &[u32]) -> Vec<u32> {
    let n = a.len() + b.len();
    let mut ae = a.to_vec();
    ae.push(u32::MAX);
    let mut be = b.to_vec();
    be.push(u32::MAX);
    let mut out = vec![0u32; n];
    let (mut i, mut j) = (0usize, 0usize);
    for o in out.iter_mut() {
        let (x, y) = (ae[i], be[j]);
        let t = (y < x) as usize;
        *o = if t == 1 { y } else { x };
        j += t;
        i += 1 - t;
    }
    out
}

/// Merge path: how many of the first `d` merged outputs come from `a` (ties favour `a`). Binary search along the
/// anti-diagonal i + j = d; the predicate "a[mid] is among the first d" is monotone in mid.
pub(crate) fn diag_split<T: Ord>(a: &[T], b: &[T], d: usize) -> usize {
    let mut lo = d.saturating_sub(b.len());
    let mut hi = d.min(a.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if a[mid] <= b[d - 1 - mid] {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

pub(crate) fn merge_seq<T: Ord + Copy>(a: &[T], b: &[T], out: &mut [T]) {
    let (mut i, mut j) = (0, 0);
    for o in out.iter_mut() {
        if j >= b.len() || (i < a.len() && a[i] <= b[j]) {
            *o = a[i];
            i += 1;
        } else {
            *o = b[j];
            j += 1;
        }
    }
}

/// p threads each merge an exactly equal share of the output, independent of the data distribution
/// (unlike splitting `a` into p pieces and binary searching `b`, which can be badly imbalanced).
pub fn merge_path_parallel<T: Ord + Copy + Send + Sync>(a: &[T], b: &[T], p: usize) -> Vec<T> {
    let n = a.len() + b.len();
    let mut out: Vec<T> = if n == 0 {
        Vec::new()
    } else {
        vec![if a.is_empty() { b[0] } else { a[0] }; n]
    };
    let cuts: Vec<(usize, usize)> = (0..=p)
        .map(|t| {
            let d = t * n / p;
            let i = if d == 0 { 0 } else { diag_split(a, b, d) };
            (i, d - i)
        })
        .collect();
    std::thread::scope(|s| {
        let mut rest = out.as_mut_slice();
        for w in cuts.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            let (chunk, r) = rest.split_at_mut((hi.0 + hi.1) - (lo.0 + lo.1));
            rest = r;
            s.spawn(move || merge_seq(&a[lo.0..hi.0], &b[lo.1..hi.1], chunk));
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_side_is_just_the_other_side() {
        assert_eq!(merge_branchless(&[], &[1, 2]), vec![1, 2]);
        assert_eq!(gallop_merge(&[4, 5], &[]).0, vec![4, 5]);
        assert_eq!(merge_path_parallel::<u32>(&[], &[], 4), Vec::<u32>::new());
    }

    #[test]
    fn the_diagonal_split_takes_from_a_while_a_is_smaller() {
        let (a, b) = ([1, 2, 3], [10, 20]);
        assert_eq!(diag_split(&a, &b, 0), 0);
        assert_eq!(diag_split(&a, &b, 2), 2);
        assert_eq!(diag_split(&a, &b, 4), 3, "all of a, then one of b");
    }
}
