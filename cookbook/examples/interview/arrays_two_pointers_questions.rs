//! RECIPE 4700 (interview): two pointers: Two Sum II and IV, 3Sum and 4Sum, Container With Most Water, Trapping Rain Water.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; recognising when a sorted array lets two pointers replace a hash map or a double loop.   Run: cargo run --release --example arrays_two_pointers_questions
//! COMMON USES: phone screens and on-sites, merging sorted streams, pair and triple searches, water and area questions.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q2. Two Sum II (sorted input, two pointers) and Two Sum IV (find a pair in a BST). [Easy] [asked: very common]
//! Q3. 3Sum and 4Sum: all unique triplets/quadruplets summing to a target (sort + two pointers + dedupe). [Medium] [asked: very common]
//! Q12. Container With Most Water and Trapping Rain Water (two pointers). [Hard] [asked: very common]
//!
//! THE SET: the arrays and strings questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   arrays_strings_hashmap_questions        hash maps and prefix sums: Q1 Q4 Q5 Q6 Q13 Q14
//!   arrays_two_pointers_questions           two pointers: Q2 Q3 Q12
//!   arrays_kadane_stock_interval_questions  Kadane, stocks and intervals: Q7 Q8 Q9 Q10
//!   arrays_in_place_bit_questions           in place and bits: Q11 Q24 Q25 Q26
//!   strings_sliding_window_questions        sliding windows and palindromes: Q15 Q16 Q17 Q18
//!   strings_parsing_questions               parsing and string building: Q19 Q20 Q21
//!   arrays_matrix_binary_search_questions   matrices and binary search: Q22 Q23 Q27
//!
//! Every question: statement, approach (brute force then optimal, complexity, pattern), Rust wrinkle, the solution,
//! a brute-force oracle with 2000 seeded xorshift cases plus edge cases, and what the interviewer is really testing.

use std::collections::BTreeSet;

// ------------------------------------------------------------------------------------------------
// test harness: deterministic xorshift64 so every run is identical and needs no `rand` crate
// ------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn vec(&mut self, n: usize, lo: i64, hi: i64) -> Vec<i64> {
        (0..n).map(|_| self.int(lo, hi)).collect()
    }
    fn string(&mut self, alphabet: &str, max_len: usize) -> String {
        let a: Vec<char> = alphabet.chars().collect();
        let n = self.below(max_len + 1);
        (0..n).map(|_| a[self.below(a.len())]).collect()
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}
const CASES: usize = 2000;

// Copied from Q1 (arrays_strings_hashmap_questions.rs) so this file runs on its own.
fn two_sum_exists_brute(nums: &[i64], target: i64) -> bool {
    (0..nums.len()).any(|i| (i + 1..nums.len()).any(|j| nums[i] + nums[j] == target))
}

// ================================================================================================
/// Q2. TWO SUM II (sorted array) and TWO SUM IV (is there a pair in a BST summing to k?).
///   numbers = [2, 7, 11, 15], target = 9 -> (0, 1);  BST [5,3,6,2,4,null,7], k = 9 -> true
///
/// APPROACH. Sorted: two pointers from both ends; sum too small -> move left up, too large -> move right down.
/// O(n) time, O(1) space. Correct because moving the pointer at the larger end can never help once the sum is
/// already too big. BST: in-order traversal is sorted, so either (a) collect and run the same two pointers
/// (O(n) space) or (b) run a forward and a backward in-order ITERATOR with explicit stacks: O(h) space.
/// RUST. Keep `right` EXCLUSIVE (`r = len`) so an empty slice does not underflow `len - 1` on `usize`.
/// Trees are `Option<Box<Node>>`; iterate with `as_deref()` to get `Option<&Node>` without moving.
/// INTERVIEWER IS TESTING: do you exploit sortedness (O(1) space), and can you turn recursion into iterators.
struct Node {
    val: i64,
    left: Option<Box<Node>>,
    right: Option<Box<Node>>,
}
fn two_sum_sorted(nums: &[i64], target: i64) -> Option<(usize, usize)> {
    let (mut l, mut r) = (0, nums.len()); // r exclusive
    while l + 1 < r {
        let s = nums[l] + nums[r - 1];
        match s.cmp(&target) {
            std::cmp::Ordering::Less => l += 1,
            std::cmp::Ordering::Greater => r -= 1,
            std::cmp::Ordering::Equal => return Some((l, r - 1)),
        }
    }
    None
}
fn build_bst(sorted: &[i64]) -> Option<Box<Node>> {
    if sorted.is_empty() {
        return None;
    }
    let mid = sorted.len() / 2;
    Some(Box::new(Node {
        val: sorted[mid],
        left: build_bst(&sorted[..mid]),
        right: build_bst(&sorted[mid + 1..]),
    }))
}
struct BstIter<'a> {
    stack: Vec<&'a Node>,
    forward: bool,
}
impl<'a> BstIter<'a> {
    fn new(root: &'a Option<Box<Node>>, forward: bool) -> Self {
        let mut it = BstIter {
            stack: vec![],
            forward,
        };
        it.push_path(root.as_deref());
        it
    }
    fn push_path(&mut self, mut cur: Option<&'a Node>) {
        while let Some(n) = cur {
            self.stack.push(n);
            cur = if self.forward {
                n.left.as_deref()
            } else {
                n.right.as_deref()
            };
        }
    }
    fn next(&mut self) -> Option<i64> {
        let n = self.stack.pop()?;
        let nxt = if self.forward {
            n.right.as_deref()
        } else {
            n.left.as_deref()
        };
        self.push_path(nxt);
        Some(n.val)
    }
}
fn find_target_bst(root: &Option<Box<Node>>, k: i64) -> bool {
    let (mut a, mut b) = (BstIter::new(root, true), BstIter::new(root, false));
    let (mut lo, mut hi) = (a.next(), b.next());
    while let (Some(x), Some(y)) = (lo, hi) {
        if x >= y {
            return false; // iterators met: never pair a node with itself
        }
        match (x + y).cmp(&k) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => lo = a.next(),
            std::cmp::Ordering::Greater => hi = b.next(),
        }
    }
    false
}
fn q2() {
    let mut rng = Rng::new(2);
    for _ in 0..CASES {
        let n = rng.below(10);
        let mut nums = rng.vec(n, -8, 8);
        nums.sort_unstable();
        let t = rng.int(-14, 14);
        let got = two_sum_sorted(&nums, t);
        assert_eq!(got.is_some(), two_sum_exists_brute(&nums, t));
        if let Some((i, j)) = got {
            assert!(i < j && nums[i] + nums[j] == t);
        }
        let mut distinct: Vec<i64> = nums.clone();
        distinct.dedup();
        let tree = build_bst(&distinct);
        assert_eq!(
            find_target_bst(&tree, t),
            two_sum_exists_brute(&distinct, t),
            "{distinct:?} {t}"
        );
    }
    assert_eq!(two_sum_sorted(&[], 1), None);
    assert!(!find_target_bst(&build_bst(&[4]), 8)); // single node must not pair with itself
}

// ================================================================================================
/// Q3. 3SUM / 4SUM. Return all UNIQUE triplets (quadruplets) that sum to the target.
///   [-1, 0, 1, 2, -1, -4], target 0 -> [[-1,-1,2], [-1,0,1]]
///
/// APPROACH. Brute force O(n^3) (O(n^4)) with a set to dedupe. Optimal: SORT, fix the first element(s) with a loop
/// and finish with the two-pointer pair scan: O(n^2) (O(n^3)) time, O(1) extra. Dedupe by skipping equal
/// neighbours at every level (after the first choice at a level) rather than by hashing. Generalises to kSum by
/// recursion down to the k = 2 base case, with early exits when the remaining slice is too short.
/// RUST. Take a sorted copy (`to_vec` + `sort_unstable`); recursion carries `cur: &mut Vec<i64>` and uses
/// push/pop (choose/unchoose). Keep `r` exclusive to avoid `usize` underflow.
/// INTERVIEWER IS TESTING: duplicate handling (the classic bug is skipping the first occurrence instead of the
/// repeats) and whether you can state the complexity as O(n^(k-1)).
fn k_sum(nums: &[i64], target: i64, k: usize) -> Vec<Vec<i64>> {
    let mut v = nums.to_vec();
    v.sort_unstable();
    let (mut out, mut cur) = (vec![], vec![]);
    k_sum_rec(&v, 0, target, k, &mut cur, &mut out);
    out
}
fn k_sum_rec(
    v: &[i64],
    start: usize,
    target: i64,
    k: usize,
    cur: &mut Vec<i64>,
    out: &mut Vec<Vec<i64>>,
) {
    if k == 2 {
        let (mut l, mut r) = (start, v.len()); // r exclusive
        while l + 1 < r {
            let s = v[l] + v[r - 1];
            if s < target {
                l += 1;
            } else if s > target {
                r -= 1;
            } else {
                cur.extend([v[l], v[r - 1]]);
                out.push(cur.clone());
                cur.truncate(cur.len() - 2);
                l += 1;
                r -= 1;
                while l < r && v[l] == v[l - 1] {
                    l += 1;
                }
                while l < r && v[r - 1] == v[r] {
                    r -= 1;
                }
            }
        }
        return;
    }
    for i in start..v.len() {
        if v.len() - i < k {
            break; // not enough elements left
        }
        if i > start && v[i] == v[i - 1] {
            continue; // same value already tried at this depth
        }
        cur.push(v[i]);
        k_sum_rec(v, i + 1, target - v[i], k - 1, cur, out);
        cur.pop();
    }
}
fn k_sum_brute(nums: &[i64], target: i64, k: usize) -> BTreeSet<Vec<i64>> {
    fn go(
        nums: &[i64],
        start: usize,
        target: i64,
        k: usize,
        cur: &mut Vec<i64>,
        out: &mut BTreeSet<Vec<i64>>,
    ) {
        if k == 0 {
            if target == 0 {
                let mut c = cur.clone();
                c.sort_unstable();
                out.insert(c);
            }
            return;
        }
        for i in start..nums.len() {
            cur.push(nums[i]);
            go(nums, i + 1, target - nums[i], k - 1, cur, out);
            cur.pop();
        }
    }
    let mut out = BTreeSet::new();
    go(nums, 0, target, k, &mut vec![], &mut out);
    out
}
fn q3() {
    let mut rng = Rng::new(3);
    for _ in 0..CASES {
        let n = rng.below(11);
        let nums = rng.vec(n, -4, 4);
        let t = rng.int(-5, 5);
        for k in [3usize, 4] {
            let got = k_sum(&nums, t, k);
            let set: BTreeSet<Vec<i64>> = got.iter().cloned().collect();
            assert_eq!(set.len(), got.len(), "duplicates returned for {nums:?}");
            assert_eq!(set, k_sum_brute(&nums, t, k), "k={k} {nums:?} {t}");
        }
    }
    assert_eq!(
        k_sum(&[-1, 0, 1, 2, -1, -4], 0, 3),
        vec![vec![-1, -1, 2], vec![-1, 0, 1]]
    );
    assert_eq!(k_sum(&[0, 0, 0, 0], 0, 3), vec![vec![0, 0, 0]]);
}

// ================================================================================================
/// Q12. CONTAINER WITH MOST WATER and TRAPPING RAIN WATER (both: heights array, two pointers).
///   container [1,8,6,2,5,4,8,3,7] -> 49;  trap [0,1,0,2,1,0,1,3,2,1,2,1] -> 6
///
/// APPROACH. Container: brute force all pairs O(n^2). Two pointers from the ends: area = width * min(h[l], h[r]);
/// move the SHORTER side inward (moving the taller can only shrink width and not raise the min). O(n), O(1).
/// Trap: brute force per bar: water = min(max-left, max-right) - h, O(n^2) or O(n) with prefix/suffix max arrays
/// (O(n) space). Optimal two pointers: keep `left_max`, `right_max`; the side with the smaller current wall is
/// bounded by its own running max, so settle that side and advance. O(n), O(1). (A monotonic stack also works.)
/// RUST. Use `usize` heights; `lm - h[l]` never underflows because `lm >= h[l]` after the `max` update.
/// Return 0 for len < 3 before computing `len - 1`.
/// INTERVIEWER IS TESTING: can you justify "move the shorter pointer", and can you explain trap without memorising.
fn max_area(h: &[usize]) -> usize {
    if h.len() < 2 {
        return 0;
    }
    let (mut l, mut r, mut best) = (0, h.len() - 1, 0);
    while l < r {
        best = best.max((r - l) * h[l].min(h[r]));
        if h[l] < h[r] { l += 1 } else { r -= 1 }
    }
    best
}
fn trap(h: &[usize]) -> usize {
    if h.len() < 3 {
        return 0;
    }
    let (mut l, mut r) = (0, h.len() - 1);
    let (mut lm, mut rm, mut water) = (0, 0, 0);
    while l < r {
        if h[l] < h[r] {
            lm = lm.max(h[l]);
            water += lm - h[l];
            l += 1;
        } else {
            rm = rm.max(h[r]);
            water += rm - h[r];
            r -= 1;
        }
    }
    water
}
fn q12() {
    let mut rng = Rng::new(12);
    for _ in 0..CASES {
        let n = rng.below(12);
        let h: Vec<usize> = (0..n).map(|_| rng.below(7)).collect();
        let mut want = 0;
        for i in 0..n {
            for j in i + 1..n {
                want = want.max((j - i) * h[i].min(h[j]));
            }
        }
        assert_eq!(max_area(&h), want, "{h:?}");
        let mut water = 0;
        for i in 0..n {
            let left = h[..=i].iter().max().unwrap();
            let right = h[i..].iter().max().unwrap();
            water += left.min(right) - h[i];
        }
        assert_eq!(trap(&h), water, "{h:?}");
    }
    assert_eq!(max_area(&[1, 8, 6, 2, 5, 4, 8, 3, 7]), 49);
    assert_eq!(trap(&[0, 1, 0, 2, 1, 0, 1, 3, 2, 1, 2, 1]), 6);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q2", q2), ("Q3", q3), ("Q12", q12)];
    for (name, q) in qs {
        q();
        println!("{name}: ok");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q2_checks() {
        q2();
    }
    #[test]
    fn q3_checks() {
        q3();
    }
    #[test]
    fn q12_checks() {
        q12();
    }

    // behaviour the header promises
    #[test]
    fn k_sum_reports_each_triple_once() {
        assert_eq!(k_sum(&[0, 0, 0, 0], 0, 3), vec![vec![0, 0, 0]]);
        assert!(k_sum(&[1, 2], 3, 3).is_empty());
    }
    #[test]
    fn water_questions_on_the_classic_inputs() {
        assert_eq!(max_area(&[1, 8, 6, 2, 5, 4, 8, 3, 7]), 49);
        assert_eq!(trap(&[4, 2, 0, 3, 2, 5]), 9);
    }
}
