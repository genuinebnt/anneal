//! Part 4: the interview classics that are all "k-way merge in disguise": the smallest range covering one element of
//! each list, the k-th smallest in a sorted matrix, the k smallest pair sums, the n-th ugly number, top-k from a stream,
//! and the median of k sorted arrays.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Smallest [lo, hi] containing at least one element of every list (ties: smallest lo). None if any list is empty.
pub fn smallest_range(lists: &[Vec<i64>]) -> Option<(i64, i64)> {
    if lists.is_empty() || lists.iter().any(|l| l.is_empty()) {
        return None;
    }
    let mut heap = BinaryHeap::new();
    let mut cur_max = i64::MIN;
    for (i, l) in lists.iter().enumerate() {
        heap.push(Reverse((l[0], i, 0usize)));
        cur_max = cur_max.max(l[0]);
    }
    let mut best = (heap.peek().unwrap().0.0, cur_max);
    while let Some(Reverse((v, i, j))) = heap.pop() {
        if cur_max - v < best.1 - best.0 {
            best = (v, cur_max);
        }
        if j + 1 == lists[i].len() {
            break; // one list exhausted: no window can cover all lists any more
        }
        let n = lists[i][j + 1];
        cur_max = cur_max.max(n);
        heap.push(Reverse((n, i, j + 1)));
    }
    Some(best)
}

pub(crate) fn smallest_range_brute(lists: &[Vec<i64>]) -> Option<(i64, i64)> {
    if lists.is_empty() || lists.iter().any(|l| l.is_empty()) {
        return None;
    }
    let mut los: Vec<i64> = lists.iter().flatten().copied().collect();
    los.sort();
    let mut best: Option<(i64, i64)> = None;
    for lo in los {
        let hi = lists
            .iter()
            .map(|l| l.iter().copied().find(|&x| x >= lo))
            .collect::<Option<Vec<_>>>()
            .map(|v| v.into_iter().max().unwrap());
        if let Some(hi) = hi
            && best.is_none_or(|b| hi - lo < b.1 - b.0)
        {
            best = Some((lo, hi));
        }
    }
    best
}

/// k-th smallest (1-based) in a matrix whose ROWS are sorted: k-way merge over rows, stop after k pops.
pub(crate) fn kth_in_matrix(m: &[Vec<i64>], k: usize) -> i64 {
    let mut heap = BinaryHeap::new();
    for (i, r) in m.iter().enumerate() {
        heap.push(Reverse((r[0], i, 0usize)));
    }
    for _ in 1..k {
        let Reverse((_, i, j)) = heap.pop().unwrap();
        if j + 1 < m[i].len() {
            heap.push(Reverse((m[i][j + 1], i, j + 1)));
        }
    }
    heap.pop().unwrap().0.0
}

/// k smallest sums a[i] + b[j]: row i of the implicit matrix is sorted, so seed one entry per row.
#[allow(clippy::needless_range_loop)] // i is the row of the implicit sorted matrix a[i] + b[j]
pub(crate) fn k_smallest_pair_sums(a: &[i64], b: &[i64], k: usize) -> Vec<i64> {
    let mut heap = BinaryHeap::new();
    for i in 0..a.len().min(k) {
        heap.push(Reverse((a[i] + b[0], i, 0usize)));
    }
    let mut out = Vec::new();
    while out.len() < k {
        let Some(Reverse((s, i, j))) = heap.pop() else {
            break;
        };
        out.push(s);
        if j + 1 < b.len() {
            heap.push(Reverse((a[i] + b[j + 1], i, j + 1)));
        }
    }
    out
}

/// n-th (1-based) number whose only prime factors come from `primes`: merge the streams p * ugly[idx_p].
pub fn nth_ugly(n: usize, primes: &[u64]) -> u64 {
    let mut ugly = vec![1u64];
    let mut idx = vec![0usize; primes.len()];
    while ugly.len() < n {
        let next = primes
            .iter()
            .zip(&idx)
            .map(|(&p, &i)| p * ugly[i])
            .min()
            .unwrap();
        ugly.push(next);
        for (k, &p) in primes.iter().enumerate() {
            if p * ugly[idx[k]] == next {
                idx[k] += 1; // advance every stream that produced it: dedupes in the same step
            }
        }
    }
    ugly[n - 1]
}

pub(crate) fn is_ugly(mut x: u64, primes: &[u64]) -> bool {
    for &p in primes {
        while x.is_multiple_of(p) {
            x /= p;
        }
    }
    x == 1
}

/// Top-k largest of a stream with a size-k min-heap: O(n log k), O(k) memory.
pub(crate) fn top_k(stream: impl Iterator<Item = i64>, k: usize) -> Vec<i64> {
    let mut h: BinaryHeap<Reverse<i64>> = BinaryHeap::new();
    for x in stream {
        if h.len() < k {
            h.push(Reverse(x));
        } else if k > 0 && x > h.peek().unwrap().0 {
            h.pop();
            h.push(Reverse(x));
        }
    }
    let mut v: Vec<i64> = h.into_iter().map(|r| r.0).collect();
    v.sort_by(|a, b| b.cmp(a));
    v
}

/// 0-based k-th smallest over several sorted arrays by binary search on the VALUE: O(k_arrays * log(range) * log n).
fn kth_of_arrays(arrs: &[Vec<i64>], k: usize) -> i64 {
    let (mut lo, mut hi) = (i64::MIN / 2, i64::MAX / 2);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let cnt: usize = arrs.iter().map(|a| a.partition_point(|&x| x <= mid)).sum();
        if cnt > k {
            hi = mid; // at least k+1 elements <= mid: answer <= mid
        } else {
            lo = mid + 1;
        }
    }
    lo
}

pub(crate) fn median_of_arrays(arrs: &[Vec<i64>]) -> (i64, i64) {
    let n: usize = arrs.iter().map(|a| a.len()).sum();
    (kth_of_arrays(arrs, (n - 1) / 2), kth_of_arrays(arrs, n / 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_list_has_no_covering_range() {
        assert_eq!(smallest_range(&[vec![1, 2], vec![]]), None);
        assert_eq!(smallest_range(&[vec![3]]), Some((3, 3)));
    }

    #[test]
    fn top_k_is_largest_first_and_k_zero_is_empty() {
        assert_eq!(top_k([3, 9, 1, 9, 4].into_iter(), 3), vec![9, 9, 4]);
        assert!(top_k([1, 2].into_iter(), 0).is_empty());
    }

    #[test]
    fn the_median_of_two_arrays_is_the_middle_pair() {
        assert_eq!(median_of_arrays(&[vec![1, 3], vec![2, 4]]), (2, 3));
        assert_eq!(kth_in_matrix(&[vec![1, 5], vec![2, 6]], 3), 5);
    }
}
