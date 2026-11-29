//! The postings algebra: sorted lists of series ids, intersected by galloping (exponential, then binary search)
//! so a short list against a huge one costs O(small * log big). Union and difference build on it.

/// First index >= `from` with `s[idx] >= target` (or s.len()), by exponential then binary search. Counts probes.
fn gallop(s: &[u32], from: usize, target: u32, probes: &mut u64) -> usize {
    let mut step = 1;
    let mut hi = from;
    while hi < s.len() && s[hi] < target {
        *probes += 1;
        hi = from + step;
        step *= 2;
    }
    let (mut lo, mut hi) = (from + step / 4, hi.min(s.len()));
    lo = lo.max(from);
    while lo < hi {
        *probes += 1;
        let mid = (lo + hi) / 2;
        if s[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}
pub(crate) fn intersect_counted(a: &[u32], b: &[u32], probes: &mut u64) -> Vec<u32> {
    let (small, big) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (mut out, mut pos) = (Vec::new(), 0);
    for &x in small {
        pos = gallop(big, pos, x, probes);
        if pos == big.len() {
            break;
        }
        if big[pos] == x {
            out.push(x);
        }
    }
    out
}
pub(crate) fn intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    intersect_counted(a, b, &mut 0)
}
pub(crate) fn union(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (mut out, mut i, mut j) = (Vec::with_capacity(a.len() + b.len()), 0, 0);
    while i < a.len() || j < b.len() {
        let take_a = j == b.len() || (i < a.len() && a[i] <= b[j]);
        let x = if take_a { a[i] } else { b[j] };
        if out.last() != Some(&x) {
            out.push(x);
        }
        if take_a { i += 1 } else { j += 1 }
    }
    out
}
pub(crate) fn difference(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut probes = 0;
    let both = intersect_counted(a, b, &mut probes);
    let mut it = both.iter().peekable();
    a.iter()
        .copied()
        .filter(|x| {
            if it.peek() == Some(&x) {
                it.next();
                false
            } else {
                true
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallop_finds_the_first_element_not_below_the_target() {
        let s = [1, 3, 5, 7, 9];
        let mut probes = 0;
        assert_eq!(gallop(&s, 0, 6, &mut probes), 3);
        assert_eq!(gallop(&s, 0, 0, &mut probes), 0);
        assert_eq!(gallop(&s, 0, 10, &mut probes), s.len());
    }

    #[test]
    fn the_set_operations_keep_lists_sorted_and_unique() {
        let (a, b) = ([1, 2, 4, 8], [2, 3, 4]);
        assert_eq!(intersect(&a, &b), [2, 4]);
        assert_eq!(union(&a, &b), [1, 2, 3, 4, 8]);
        assert_eq!(difference(&a, &b), [1, 8]);
        assert_eq!(difference(&a, &[]), a);
    }
}
