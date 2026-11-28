//! RECIPE 4705 (interview): matrices and binary search: Spiral Matrix, Rotate Image, Set Matrix Zeroes, rotated arrays, search on the answer.
//! LEVEL: intermediate
//! Use in: preparing for coding interviews; walking a grid by its boundaries, and binary searching any monotonic predicate.   Run: cargo run --release --example arrays_matrix_binary_search_questions
//! COMMON USES: phone screens and on-sites, image and table transforms, capacity planning, sorted lookups.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://neetcode.io/practice , https://interviewing.io/rust-interview-questions , https://cp-algorithms.com/
//!
//! QUESTION BANK (a generator reads these lines; the arrays and strings set below shares one numbering)
//! Q22. Spiral Matrix, Rotate Image and Set Matrix Zeroes. [Medium] [asked: very common]
//! Q23. Search in Rotated Sorted Array and Find Minimum in Rotated Sorted Array. [Medium] [asked: very common]
//! Q27. Binary search variants: lower/upper bound, search insert position, sqrt(x), Koko Eating Bananas (search on the answer). [Medium] [asked: very common]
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

// ================================================================================================
/// Q22. MATRIX: SPIRAL MATRIX (return elements in spiral order), ROTATE IMAGE (n x n, 90 degrees clockwise, in
/// place), SET MATRIX ZEROES (if a cell is 0 set its whole row and column to 0, O(1) extra space).
///   [[1,2,3],[4,5,6],[7,8,9]] -> spiral [1,2,3,6,9,8,7,4,5];  rotated [[7,4,1],[8,5,2],[9,6,3]]
///
/// APPROACH. Spiral: shrink four boundaries (top, bottom, left, right); after each side re-check that the
/// remaining rectangle is non-empty (or the single row/column gets visited twice). O(mn). Rotate: TRANSPOSE then
/// reverse each row (counter-clockwise: reverse rows first or transpose along the anti-diagonal), O(n^2), O(1).
/// Set zeroes: use the first row and first column as the marker arrays, remembering separately whether they
/// themselves contained a zero: O(mn) time, O(1) space (the O(m+n) version uses two bool vectors).
/// RUST. Boundaries go negative (right - 1 at 0), so use `i32`/`isize` and cast at indexing, or `checked_sub`.
/// Swapping `m[i][j]` with `m[j][i]` needs two `&mut` into the same Vec: copy through a temp (cells are `Copy`) or
/// use `split_at_mut`; `std::mem::swap(&mut m[i][j], &mut m[j][i])` does not compile.
/// INTERVIEWER IS TESTING: non-square shapes, single row/column, and the first-row/column flag subtlety.
fn spiral_order(m: &[Vec<i32>]) -> Vec<i32> {
    if m.is_empty() {
        return vec![];
    }
    let (mut top, mut bot) = (0i32, m.len() as i32 - 1);
    let (mut left, mut right) = (0i32, m[0].len() as i32 - 1);
    let mut out = vec![];
    while top <= bot && left <= right {
        for c in left..=right {
            out.push(m[top as usize][c as usize]);
        }
        top += 1;
        for r in top..=bot {
            out.push(m[r as usize][right as usize]);
        }
        right -= 1;
        if top <= bot {
            for c in (left..=right).rev() {
                out.push(m[bot as usize][c as usize]);
            }
            bot -= 1;
        }
        if left <= right {
            for r in (top..=bot).rev() {
                out.push(m[r as usize][left as usize]);
            }
            left += 1;
        }
    }
    out
}
fn spiral_oracle(m: &[Vec<i32>]) -> Vec<i32> {
    let (rows, cols) = (m.len(), m[0].len());
    let mut seen = vec![vec![false; cols]; rows];
    let dirs: [(isize, isize); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
    let (mut r, mut c, mut d, mut out) = (0usize, 0usize, 0, vec![]);
    for _ in 0..rows * cols {
        out.push(m[r][c]);
        seen[r][c] = true;
        let step = |d: usize, r: usize, c: usize| -> Option<(usize, usize)> {
            let nr = r.checked_add_signed(dirs[d].0)?;
            let nc = c.checked_add_signed(dirs[d].1)?;
            (nr < rows && nc < cols && !seen[nr][nc]).then_some((nr, nc))
        };
        if step(d, r, c).is_none() {
            d = (d + 1) % 4;
        }
        if let Some((nr, nc)) = step(d, r, c) {
            (r, c) = (nr, nc);
        }
    }
    out
}
#[allow(clippy::needless_range_loop)] // the index names a cell in more than one place
fn rotate_image(m: &mut [Vec<i32>]) {
    let n = m.len();
    for i in 0..n {
        for j in i + 1..n {
            let t = m[i][j];
            m[i][j] = m[j][i];
            m[j][i] = t;
        }
    }
    m.iter_mut().for_each(|row| row.reverse());
}
fn set_zeroes(m: &mut [Vec<i32>]) {
    let (rows, cols) = (m.len(), m[0].len());
    let first_row_zero = m[0].contains(&0);
    let first_col_zero = m.iter().any(|r| r[0] == 0);
    for i in 1..rows {
        for j in 1..cols {
            if m[i][j] == 0 {
                m[i][0] = 0;
                m[0][j] = 0;
            }
        }
    }
    for i in 1..rows {
        for j in 1..cols {
            if m[i][0] == 0 || m[0][j] == 0 {
                m[i][j] = 0;
            }
        }
    }
    if first_row_zero {
        m[0].iter_mut().for_each(|x| *x = 0);
    }
    if first_col_zero {
        m.iter_mut().for_each(|r| r[0] = 0);
    }
}
fn rand_matrix(rng: &mut Rng, rows: usize, cols: usize, zero_chance: usize) -> Vec<Vec<i32>> {
    (0..rows)
        .map(|_| {
            (0..cols)
                .map(|_| {
                    if rng.below(zero_chance) == 0 {
                        0
                    } else {
                        1 + rng.below(9) as i32
                    }
                })
                .collect()
        })
        .collect()
}
fn q22() {
    let mut rng = Rng::new(22);
    for _ in 0..CASES {
        let (r, c) = (1 + rng.below(5), 1 + rng.below(5));
        let m = rand_matrix(&mut rng, r, c, 6);
        assert_eq!(spiral_order(&m), spiral_oracle(&m), "{m:?}");
        let mut z = m.clone();
        set_zeroes(&mut z);
        let want: Vec<Vec<i32>> = (0..r)
            .map(|i| {
                (0..c)
                    .map(|j| {
                        if (0..c).any(|jj| m[i][jj] == 0) || (0..r).any(|ii| m[ii][j] == 0) {
                            0
                        } else {
                            m[i][j]
                        }
                    })
                    .collect()
            })
            .collect();
        assert_eq!(z, want, "{m:?}");
        let n = 1 + rng.below(5);
        let sq = rand_matrix(&mut rng, n, n, 100);
        let mut rot = sq.clone();
        rotate_image(&mut rot);
        for i in 0..n {
            for j in 0..n {
                assert_eq!(rot[j][n - 1 - i], sq[i][j]);
            }
        }
    }
    let m = vec![vec![1, 2, 3], vec![4, 5, 6], vec![7, 8, 9]];
    assert_eq!(spiral_order(&m), vec![1, 2, 3, 6, 9, 8, 7, 4, 5]);
    let mut r = m.clone();
    rotate_image(&mut r);
    assert_eq!(r, vec![vec![7, 4, 1], vec![8, 5, 2], vec![9, 6, 3]]);
}

// ================================================================================================
/// Q23. SEARCH IN ROTATED SORTED ARRAY and FIND MINIMUM IN ROTATED SORTED ARRAY.
///   [4,5,6,7,0,1,2], target 0 -> index 4;  min -> 0.  Follow-up: duplicates allowed (min only).
///
/// APPROACH. Linear scan O(n). Binary search O(log n): at every step at least one half is sorted. Search: decide
/// which half is sorted (`nums[lo] <= nums[mid]` means the left is), test whether the target lies inside the sorted
/// half's range, and go there, else go to the other half. Min: compare `nums[mid]` with `nums[hi]`: if mid is
/// greater, the minimum is right of mid; if smaller, mid could be the minimum (keep it). With duplicates and
/// `nums[mid] == nums[hi]` we can only discard `hi` (worst case O(n)).
/// RUST. Use half-open `[lo, hi)` and `mid = lo + (hi - lo) / 2` (never `(lo + hi) / 2`, which can overflow for
/// big indices). Return `Option<usize>`.
/// INTERVIEWER IS TESTING: the strict-vs-non-strict comparisons at the boundaries and the duplicates discussion.
fn search_rotated(nums: &[i64], target: i64) -> Option<usize> {
    let (mut lo, mut hi) = (0, nums.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if nums[mid] == target {
            return Some(mid);
        }
        if nums[lo] <= nums[mid] {
            if nums[lo] <= target && target < nums[mid] {
                hi = mid
            } else {
                lo = mid + 1
            }
        } else if nums[mid] < target && target <= nums[hi - 1] {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}
fn find_min_rotated(nums: &[i64]) -> i64 {
    let (mut lo, mut hi) = (0, nums.len() - 1);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if nums[mid] > nums[hi] {
            lo = mid + 1;
        } else if nums[mid] < nums[hi] {
            hi = mid;
        } else {
            hi -= 1; // duplicates: cannot tell which side; safe to drop hi
        }
    }
    nums[lo]
}
fn q23() {
    let mut rng = Rng::new(23);
    for _ in 0..CASES {
        let n = 1 + rng.below(10);
        let mut v = Vec::with_capacity(n);
        let mut x = rng.int(-5, 5);
        for _ in 0..n {
            v.push(x);
            x += rng.int(1, 3);
        }
        v.rotate_left(rng.below(n));
        let t = rng.int(-6, 35);
        assert_eq!(
            search_rotated(&v, t),
            v.iter().position(|&y| y == t),
            "{v:?} {t}"
        );
        assert_eq!(find_min_rotated(&v), *v.iter().min().unwrap());
        // duplicates (non-decreasing then rotated) for the minimum
        let mut d: Vec<i64> = (0..n).map(|_| rng.int(0, 3)).collect();
        d.sort_unstable();
        d.rotate_left(rng.below(n));
        assert_eq!(find_min_rotated(&d), *d.iter().min().unwrap(), "{d:?}");
    }
    assert_eq!(search_rotated(&[4, 5, 6, 7, 0, 1, 2], 0), Some(4));
    assert_eq!(search_rotated(&[1], 0), None);
    assert_eq!(find_min_rotated(&[2, 2, 2, 0, 1, 2]), 0);
}

// ================================================================================================
/// Q27. BINARY SEARCH VARIANTS: LOWER BOUND / UPPER BOUND (first index >= x / > x), SEARCH INSERT POSITION,
/// SQRT(x) (floor, no `sqrt`), KOKO EATING BANANAS (min speed k so all piles are eaten in h hours: SEARCH ON THE ANSWER).
///   lower_bound([1,2,2,2,3], 2) = 1, upper_bound = 4;  sqrt(8) = 2;  piles [3,6,7,11], h = 8 -> 4
///
/// APPROACH. Brute force is a linear scan. All of these are the SAME template: given a monotone predicate
/// (false...false true...true) over a range, find the FIRST true with `lo < hi` half-open binary search:
/// `mid = lo + (hi - lo) / 2; if pred(mid) { hi = mid } else { lo = mid + 1 }`. lower bound: `a[i] >= x`;
/// upper bound: `a[i] > x`; insert position = lower bound; count of x = upper - lower; sqrt: first m with
/// `m*m > x`, minus one; Koko: first k with `sum(ceil(p / k)) <= h`. O(log range) predicate calls.
/// RUST. `mid*mid` overflows: widen to `u128` (or use `checked_mul`). `u64::div_ceil` avoids the `(p + k - 1) / k`
/// overflow idiom. `slice::partition_point` is the std version of the template; know it. The answer range for sqrt is
/// `[0, min(x, 2^32)]`; for Koko `[1, max pile]`.
/// INTERVIEWER IS TESTING: loop invariant (`lo < hi`, `hi = mid`) vs the `lo <= hi` variant, off-by-one, overflow.
fn first_true(mut lo: u64, mut hi: u64, pred: impl Fn(u64) -> bool) -> u64 {
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if pred(mid) { hi = mid } else { lo = mid + 1 }
    }
    lo
}
fn lower_bound(a: &[i64], x: i64) -> usize {
    first_true(0, a.len() as u64, |i| a[i as usize] >= x) as usize
}
fn upper_bound(a: &[i64], x: i64) -> usize {
    first_true(0, a.len() as u64, |i| a[i as usize] > x) as usize
}
fn my_sqrt(x: u64) -> u64 {
    first_true(0, x.min(1 << 32) + 1, |m| {
        (m as u128) * (m as u128) > x as u128
    }) - 1
}
fn min_eating_speed(piles: &[u64], h: u64) -> u64 {
    let max = *piles.iter().max().unwrap();
    first_true(1, max + 1, |k| {
        piles.iter().map(|&p| p.div_ceil(k)).sum::<u64>() <= h
    })
}
fn q27() {
    let mut rng = Rng::new(27);
    for _ in 0..CASES {
        let n = rng.below(12);
        let mut a = rng.vec(n, 0, 6);
        a.sort_unstable();
        let x = rng.int(-1, 7);
        assert_eq!(lower_bound(&a, x), a.partition_point(|&y| y < x));
        assert_eq!(upper_bound(&a, x), a.partition_point(|&y| y <= x));
        assert_eq!(lower_bound(&a, x), a.iter().take_while(|&&y| y < x).count()); // search insert position
        let v = rng.next() >> rng.below(64);
        let r = my_sqrt(v) as u128;
        assert!(
            r * r <= v as u128 && (r + 1) * (r + 1) > v as u128,
            "sqrt({v}) = {r}"
        );
        let piles: Vec<u64> = (0..1 + rng.below(6))
            .map(|_| 1 + rng.below(30) as u64)
            .collect();
        let h = piles.len() as u64 + rng.below(40) as u64;
        let want = (1..)
            .find(|&k| piles.iter().map(|&p| p.div_ceil(k)).sum::<u64>() <= h)
            .unwrap();
        assert_eq!(min_eating_speed(&piles, h), want, "{piles:?} h={h}");
    }
    assert_eq!(my_sqrt(8), 2);
    assert_eq!(my_sqrt(0), 0);
    assert_eq!(my_sqrt(u64::MAX), 4_294_967_295);
    assert_eq!(min_eating_speed(&[3, 6, 7, 11], 8), 4);
    assert_eq!(min_eating_speed(&[30, 11, 23, 4, 20], 5), 30);
    assert_eq!(lower_bound(&[1, 2, 2, 2, 3], 2), 1);
    assert_eq!(upper_bound(&[1, 2, 2, 2, 3], 2), 4);
}

fn main() {
    let qs: [(&str, fn()); 3] = [("Q22", q22), ("Q23", q23), ("Q27", q27)];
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
    fn q22_checks() {
        q22();
    }
    #[test]
    fn q23_checks() {
        q23();
    }
    #[test]
    fn q27_checks() {
        q27();
    }

    // behaviour the header promises
    #[test]
    fn spiral_walks_the_rim_then_the_middle() {
        let m = vec![vec![1, 2, 3], vec![4, 5, 6], vec![7, 8, 9]];
        assert_eq!(spiral_order(&m), vec![1, 2, 3, 6, 9, 8, 7, 4, 5]);
    }
    #[test]
    fn rotated_search_finds_the_pivot_side() {
        assert_eq!(search_rotated(&[4, 5, 6, 7, 0, 1, 2], 0), Some(4));
        assert_eq!(search_rotated(&[4, 5, 6, 7, 0, 1, 2], 3), None);
        assert_eq!(find_min_rotated(&[3, 4, 5, 1, 2]), 1);
    }
}
