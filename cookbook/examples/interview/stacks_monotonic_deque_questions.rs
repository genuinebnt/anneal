//! RECIPE 4723 (interview): monotonic stacks and deques: next greater element, daily temperatures, largest rectangle, trapping rain water, sliding window maximum.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode monotonic stack tag); answering "the next bigger one" for every element in O(n).   Run: cargo run --release --example stacks_monotonic_deque_questions
//! COMMON USES: next-greater problems, stock spans, skyline and histogram questions, windowed maxima in streams.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q8. Next greater element (I, circular II) and daily temperatures with a monotonic stack. [Medium] [asked: very common]
//! Q9. Largest rectangle in a histogram, and the maximal rectangle of 1s in a binary matrix. [Hard] [asked: common]
//! Q10. Trapping rain water: two pointers and monotonic stack. [Hard] [asked: very common]
//! Q11. Sliding window maximum with a deque in O(n). [Hard] [asked: very common]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

use std::collections::{HashMap, VecDeque};

// ---------------------------------------------------------------------------------------------------------------------
// Plumbing: seeded xorshift and random vector helper.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}
fn rand_vec(r: &mut Rng, max_len: usize, lo: i32, hi: i32) -> Vec<i32> {
    let n = r.range(max_len + 1);
    (0..n).map(|_| r.int(lo, hi)).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q8. Monotonic stack, the pattern behind many "next greater/smaller" questions. (a) Next greater element: for each x, the first larger value
// to its right, else -1: [2,1,2,4,3] -> [4,2,4,-1,-1]. (b) Circular version (II): the array wraps around. (c) Daily temperatures: days to wait
// for a warmer day. (d) Next Greater Element I: answer for a subset of values. Approach: keep a stack of INDICES whose answer is pending, values
// decreasing from bottom to top; a new larger element resolves everything it beats. Each index is pushed and popped once: O(n) time and space.
// Circular: iterate 0..2n, push only in the first pass. Rust wrinkle: `while let Some(&j) = st.last()` peeks without popping and the borrow
// ends before `st.pop()`; results are written by index so no map from value is needed (that is only for NGE I, duplicates break it).
// Mistakes: strict vs non-strict comparison with duplicates (next STRICTLY greater), O(n^2) rescans. Follow-ups: previous smaller, stock span.
// ---------------------------------------------------------------------------------------------------------------------
fn next_greater(nums: &[i32], circular: bool) -> Vec<i32> {
    let n = nums.len();
    let mut res = vec![-1; n];
    let mut st: Vec<usize> = Vec::new();
    for i in 0..if circular { 2 * n } else { n } {
        let x = nums[i % n];
        while let Some(&j) = st.last() {
            if nums[j] < x {
                res[j] = x;
                st.pop();
            } else {
                break;
            }
        }
        if i < n {
            st.push(i);
        }
    }
    res
}
fn daily_temperatures(t: &[i32]) -> Vec<usize> {
    let mut res = vec![0; t.len()];
    let mut st: Vec<usize> = Vec::new();
    for i in 0..t.len() {
        while let Some(&j) = st.last() {
            if t[j] < t[i] {
                res[j] = i - j;
                st.pop();
            } else {
                break;
            }
        }
        st.push(i);
    }
    res
}
fn next_greater_i(nums1: &[i32], nums2: &[i32]) -> Vec<i32> {
    let ng = next_greater(nums2, false);
    let at: HashMap<i32, i32> = nums2.iter().copied().zip(ng).collect(); // values are distinct in NGE I
    nums1.iter().map(|x| at[x]).collect()
}
fn q8() {
    assert_eq!(next_greater(&[2, 1, 2, 4, 3], false), vec![4, 2, 4, -1, -1]);
    assert_eq!(next_greater(&[1, 2, 1], true), vec![2, -1, 2]);
    assert_eq!(
        daily_temperatures(&[73, 74, 75, 71, 69, 72, 76, 73]),
        vec![1, 1, 4, 2, 1, 1, 0, 0]
    );
    assert_eq!(next_greater_i(&[4, 1, 2], &[1, 3, 4, 2]), vec![-1, 3, -1]);
    let mut r = Rng(0x2008);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 14, -4, 4);
        let n = v.len();
        let brute = |circ: bool| -> Vec<i32> {
            (0..n)
                .map(|i| {
                    (1..if circ { n } else { n - i })
                        .map(|d| v[(i + d) % n])
                        .find(|&x| x > v[i])
                        .unwrap_or(-1)
                })
                .collect()
        };
        assert_eq!(next_greater(&v, false), brute(false));
        assert_eq!(next_greater(&v, true), brute(true));
        let wait: Vec<usize> = (0..n)
            .map(|i| (i + 1..n).find(|&j| v[j] > v[i]).map_or(0, |j| j - i))
            .collect();
        assert_eq!(daily_temperatures(&v), wait);
        let mut perm: Vec<i32> = (0..8).collect();
        for i in (1..8).rev() {
            perm.swap(i, r.range(i + 1));
        }
        let sub: Vec<i32> = perm.iter().copied().filter(|_| r.range(2) == 0).collect();
        let want: Vec<i32> = sub
            .iter()
            .map(|x| {
                let p = perm.iter().position(|y| y == x).unwrap();
                perm[p + 1..].iter().copied().find(|y| y > x).unwrap_or(-1)
            })
            .collect();
        assert_eq!(next_greater_i(&sub, &perm), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q9. (a) Largest rectangle in a histogram: [2,1,5,6,2,3] -> 10 (5 and 6, width 2). (b) Maximal rectangle: the largest rectangle containing
// only 1s in a binary matrix. Approach (a): monotonic stack of INCREASING heights; when a bar is shorter than the top, pop: the popped bar is
// the minimum of a maximal span whose left edge is the new top + 1 and right edge is the current index. Append a sentinel height 0 to flush.
// O(n) time, O(n) space (brute force: O(n^2) over all pairs with a running min). (b): turn each row into a histogram of consecutive 1s above
// (heights update in O(cols)) and run (a): O(rows*cols). Rust wrinkle: the sentinel is the loop running to `i == n` with height 0, so no
// second cleanup loop; widths come from `st.last()` (None = reaches the left border). Mistakes: using `>` instead of `>=` (fine) but
// computing width as `i - top` instead of `i - left - 1`; forgetting to flush; using i32 for areas that overflow.
// ---------------------------------------------------------------------------------------------------------------------
fn largest_rect(h: &[usize]) -> usize {
    let (mut st, mut best): (Vec<usize>, usize) = (vec![], 0);
    for i in 0..=h.len() {
        let cur = if i == h.len() { 0 } else { h[i] };
        while let Some(&top) = st.last() {
            if h[top] < cur {
                break;
            }
            st.pop();
            let width = st.last().map_or(i, |&l| i - l - 1);
            best = best.max(h[top] * width);
        }
        st.push(i);
    }
    best
}
fn maximal_rectangle(m: &[Vec<u8>]) -> usize {
    let cols = m.first().map_or(0, |r| r.len());
    let mut heights = vec![0usize; cols];
    let mut best = 0;
    for row in m {
        for (h, &c) in heights.iter_mut().zip(row) {
            *h = if c == 1 { *h + 1 } else { 0 };
        }
        best = best.max(largest_rect(&heights));
    }
    best
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn q9() {
    assert_eq!(largest_rect(&[2, 1, 5, 6, 2, 3]), 10);
    assert_eq!(largest_rect(&[]), 0);
    assert_eq!(largest_rect(&[4]), 4);
    assert_eq!(largest_rect(&[2, 2, 2]), 6);
    let m: Vec<Vec<u8>> = ["10100", "10111", "11111", "10010"]
        .iter()
        .map(|s| s.bytes().map(|b| b - b'0').collect())
        .collect();
    assert_eq!(maximal_rectangle(&m), 6);
    let mut r = Rng(0x2009);
    for _ in 0..2000 {
        let h: Vec<usize> = (0..r.range(10)).map(|_| r.range(7)).collect();
        let mut best = 0;
        for i in 0..h.len() {
            let mut mn = usize::MAX;
            for j in i..h.len() {
                mn = mn.min(h[j]);
                best = best.max(mn * (j - i + 1));
            }
        }
        assert_eq!(largest_rect(&h), best);
        let (rows, cols) = (r.range(5), 1 + r.range(5));
        let mat: Vec<Vec<u8>> = (0..rows)
            .map(|_| (0..cols).map(|_| r.range(2) as u8).collect())
            .collect();
        let mut want = 0;
        for r1 in 0..rows {
            for r2 in r1..rows {
                for c1 in 0..cols {
                    for c2 in c1..cols {
                        if (r1..=r2).all(|i| (c1..=c2).all(|j| mat[i][j] == 1)) {
                            want = want.max((r2 - r1 + 1) * (c2 - c1 + 1));
                        }
                    }
                }
            }
        }
        assert_eq!(maximal_rectangle(&mat), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Trapping rain water: heights [0,1,0,2,1,0,1,3,2,1,2,1] -> 6 units of water after rain. Water above bar i = min(max_left, max_right) - h[i].
// Approaches: (1) prefix/suffix max arrays: O(n) time, O(n) space. (2) TWO POINTERS: move the side with the smaller bar; its water is
// decided by its own side's max because the other side's max is at least as high: O(n) time, O(1) space. (3) monotonic stack: when a taller
// bar arrives, pop the valley and add the bounded rectangle layer: O(n) time, O(n) space. Rust wrinkle: pointers are `usize` with `lo < hi`
// (no `hi - 1` underflow because we test before moving); the stack version pops indices. Mistakes: moving the wrong pointer; counting negative water.
// Follow-ups: 2D trapping rain water (priority queue, Dijkstra-like), container with most water.
// ---------------------------------------------------------------------------------------------------------------------
fn trap_two_pointers(h: &[i32]) -> i32 {
    if h.is_empty() {
        return 0;
    }
    let (mut lo, mut hi) = (0usize, h.len() - 1);
    let (mut lmax, mut rmax, mut water) = (0, 0, 0);
    while lo < hi {
        if h[lo] < h[hi] {
            lmax = lmax.max(h[lo]);
            water += lmax - h[lo];
            lo += 1;
        } else {
            rmax = rmax.max(h[hi]);
            water += rmax - h[hi];
            hi -= 1;
        }
    }
    water
}
fn trap_stack(h: &[i32]) -> i32 {
    let (mut st, mut water): (Vec<usize>, i32) = (vec![], 0);
    for i in 0..h.len() {
        while let Some(&top) = st.last() {
            if h[top] >= h[i] {
                break;
            }
            st.pop();
            if let Some(&left) = st.last() {
                let bounded = h[left].min(h[i]) - h[top];
                water += bounded * (i - left - 1) as i32;
            }
        }
        st.push(i);
    }
    water
}
fn q10() {
    let x = [0, 1, 0, 2, 1, 0, 1, 3, 2, 1, 2, 1];
    assert_eq!((trap_two_pointers(&x), trap_stack(&x)), (6, 6));
    assert_eq!(trap_two_pointers(&[4, 2, 0, 3, 2, 5]), 9);
    assert_eq!(trap_two_pointers(&[]), 0);
    let mut r = Rng(0x200A);
    for _ in 0..2000 {
        let h = rand_vec(&mut r, 16, 0, 6);
        let want: i32 = (0..h.len())
            .map(|i| {
                (h[..=i]
                    .iter()
                    .max()
                    .unwrap()
                    .min(h[i..].iter().max().unwrap())
                    - h[i])
                    .max(0)
            })
            .sum();
        assert_eq!(trap_two_pointers(&h), want);
        assert_eq!(trap_stack(&h), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Sliding window maximum: for each window of size k, the maximum. [1,3,-1,-3,5,3,6,7], k=3 -> [3,3,5,5,6,7]. Brute force O(n*k).
// Optimal O(n): a DEQUE of indices with strictly decreasing values; the front is always the window maximum. For each new element: pop the
// front if it left the window (index <= i-k), pop the back while it is <= the new value (it can never be a maximum again), push, and
// record the front once i >= k-1. Each index enters and leaves once. Rust wrinkle: `VecDeque<usize>` holds indices (so expiry is a
// comparison, no element search); `back()`/`front()` return `Option<&usize>`, copied with `&`. Mistakes: storing values (cannot expire),
// `<` instead of `<=` (keeps duplicates, still correct but grows), k > n. Follow-ups: sliding minimum, window median (Q17), max of all subarrays.
// ---------------------------------------------------------------------------------------------------------------------
fn sliding_max(v: &[i32], k: usize) -> Vec<i32> {
    let mut dq: VecDeque<usize> = VecDeque::new();
    let mut out = Vec::with_capacity(v.len().saturating_sub(k) + 1);
    for i in 0..v.len() {
        if dq.front().is_some_and(|&f| f + k <= i) {
            dq.pop_front();
        }
        while dq.back().is_some_and(|&b| v[b] <= v[i]) {
            dq.pop_back();
        }
        dq.push_back(i);
        if i + 1 >= k {
            out.push(v[*dq.front().unwrap()]);
        }
    }
    out
}
fn q11() {
    assert_eq!(
        sliding_max(&[1, 3, -1, -3, 5, 3, 6, 7], 3),
        vec![3, 3, 5, 5, 6, 7]
    );
    assert_eq!(sliding_max(&[1], 1), vec![1]);
    assert_eq!(sliding_max(&[9, 9, 9], 2), vec![9, 9]);
    let mut r = Rng(0x200B);
    for _ in 0..2000 {
        let v = rand_vec(&mut r, 20, -5, 5);
        if v.is_empty() {
            continue;
        }
        let k = 1 + r.range(v.len());
        let want: Vec<i32> = v.windows(k).map(|w| *w.iter().max().unwrap()).collect();
        assert_eq!(sliding_max(&v, k), want);
    }
}

fn main() {
    q8();
    println!("Q8: ok");
    q9();
    println!("Q9: ok");
    q10();
    println!("Q10: ok");
    q11();
    println!("Q11: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q8_checks() {
        q8();
    }
    #[test]
    fn q9_checks() {
        q9();
    }
    #[test]
    fn q10_checks() {
        q10();
    }
    #[test]
    fn q11_checks() {
        q11();
    }

    // behaviour the header promises
    #[test]
    fn monotonic_answers_on_the_classic_inputs() {
        assert_eq!(next_greater(&[1, 2, 1], true), vec![2, -1, 2]);
        assert_eq!(
            daily_temperatures(&[73, 74, 75, 71, 69, 72, 76, 73]),
            vec![1, 1, 4, 2, 1, 1, 0, 0]
        );
        assert_eq!(largest_rect(&[2, 1, 5, 6, 2, 3]), 10);
        assert_eq!(
            sliding_max(&[1, 3, -1, -3, 5, 3, 6, 7], 3),
            vec![3, 3, 5, 5, 6, 7]
        );
    }
}
