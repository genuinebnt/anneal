//! RECIPE 4750 (interview): binary-trie interview questions in Rust: maximum XOR of a pair, XOR queries with a bound, maximum XOR subarray, counting pairs by XOR range.
//! LEVEL: advanced
//! Use in: coding interviews (LeetCode 421, 1707, 1803) and any search for the best bitwise match among stored numbers.   Run: cargo run --release --example tries_binary_xor_questions
//! COMMON USES: XOR maximisation, a trie over the bits of integers, offline queries sorted by a bound, prefix XORs.
#![allow(dead_code)]
//! Read: https://www.techinterview.org/post/3233474786/word-search-ii-trie-pattern-recognition/ , https://www.techinterview.org/post/3233463531/trie-interview-patterns-autocomplete/ ,
//! https://rust-unofficial.github.io/too-many-lists/
//! See also: examples/interview/tries_core_questions.rs (the basics: one trie built three ways; the tries_core_* files build on it)
//! Part 2 of 6 of the advanced trie questions. Before: tries_advanced_questions.rs (Q1). Next: tries_bulk_pattern_matching.rs (Q6-Q8).
//!
//! QUESTION BANK
//! Q2. Maximum XOR of two numbers in an array with a binary trie (LeetCode 421). [Medium] [asked: very common]
//! Q3. Maximum XOR with an element not exceeding m, for many queries (offline sort + binary trie, LeetCode 1707). [Hard] [asked: common]
//! Q4. Maximum XOR of any non-empty subarray (prefix XORs + binary trie). [Medium] [asked: common]
//! Q5. Count pairs whose XOR lies in [low, high] (binary trie with subtree counts, LeetCode 1803). [Hard] [asked: occasional]

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift, random words, letter index.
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
}

// ---------------------------------------------------------------------------------------------------------------------
// Binary trie shared by Q2-Q5: fixed-width numbers, one level per bit from the most significant, children `[u32; 2]` (0 = none), and a
// ---------------------------------------------------------------------------------------------------------------------
struct BitTrie {
    ch: Vec<[u32; 2]>,
    cnt: Vec<u32>,
    bits: u32,
}
impl BitTrie {
    fn new(bits: u32) -> Self {
        BitTrie {
            ch: vec![[0; 2]],
            cnt: vec![0],
            bits,
        }
    }
    fn insert(&mut self, x: u32) {
        let mut cur = 0usize;
        self.cnt[0] += 1;
        for b in (0..self.bits).rev() {
            let bit = ((x >> b) & 1) as usize;
            if self.ch[cur][bit] == 0 {
                self.ch.push([0; 2]);
                self.cnt.push(0);
                let id = (self.ch.len() - 1) as u32;
                self.ch[cur][bit] = id;
            }
            cur = self.ch[cur][bit] as usize;
            self.cnt[cur] += 1;
        }
    }
    /// max over stored `a` of `x ^ a`: at each bit prefer the child whose bit is the OPPOSITE of x's bit. None if empty.
    fn max_xor(&self, x: u32) -> Option<u32> {
        if self.cnt[0] == 0 {
            return None;
        }
        let (mut cur, mut res) = (0usize, 0u32);
        for b in (0..self.bits).rev() {
            let bit = ((x >> b) & 1) as usize;
            if self.ch[cur][bit ^ 1] != 0 {
                res |= 1 << b;
                cur = self.ch[cur][bit ^ 1] as usize;
            } else {
                cur = self.ch[cur][bit] as usize; // must exist: the trie is non-empty and every inner node has a child
            }
        }
        Some(res)
    }
    /// number of stored `a` with `x ^ a < k`.
    fn count_xor_less(&self, x: u32, k: u32) -> u64 {
        if k >> self.bits != 0 {
            return self.cnt[0] as u64; // k exceeds every possible xor
        }
        let (mut cur, mut total) = (0usize, 0u64);
        for b in (0..self.bits).rev() {
            let (xb, kb) = (((x >> b) & 1) as usize, ((k >> b) & 1) as usize);
            if kb == 1 {
                let same = self.ch[cur][xb]; // xor bit would be 0 < 1: the whole subtree is smaller
                if same != 0 {
                    total += self.cnt[same as usize] as u64;
                }
                cur = self.ch[cur][xb ^ 1] as usize; // xor bit 1 == k's bit: keep matching
            } else {
                cur = self.ch[cur][xb] as usize; // xor bit must be 0 to stay <= k's prefix
            }
            if cur == 0 {
                break;
            }
        }
        total // equal-to-k numbers are not counted: strictly less
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q2. Maximum XOR of two numbers (LeetCode 421).
// Approach A (brute): all pairs, O(n^2). Approach B (binary trie): insert every number's 31 bits; for each number walk greedily choosing the
// opposite bit when it exists (the higher bit dominates everything below it, so greedy is optimal). O(31 n) time, O(31 n) space.
// Approach C (hash set of prefixes): for bit from high to low, grow the answer mask and check whether two prefixes XOR to the candidate. Same O(31 n).
// Rust wrinkle: `[u32; 2]` children in a `Vec` (arena) means no Box and no Option; the greedy step reads the Copy index first, then moves.
// Use `u32` (or `u64`) explicitly: shifting `1i32 << 31` overflows into the sign bit.
// Interviewer is testing: why greedy per bit is correct, bit width choice, handling a single element (answer 0) and equal numbers.
// Mistakes: iterating bits LSB-first; walking only into existing branches of the same bit (the max needs the opposite); width too small.
// Follow-ups: online insertion (the trie already supports it); values up to 10^18 (use 60 bits); minimum XOR pair (sort + adjacent).
// ---------------------------------------------------------------------------------------------------------------------
fn max_xor_pair(nums: &[u32]) -> u32 {
    let mut t = BitTrie::new(31);
    nums.iter().for_each(|&x| t.insert(x));
    nums.iter().filter_map(|&x| t.max_xor(x)).max().unwrap_or(0)
}
fn q2() {
    assert_eq!(max_xor_pair(&[3, 10, 5, 25, 2, 8]), 28);
    assert_eq!(
        max_xor_pair(&[14, 70, 53, 83, 49, 91, 36, 80, 92, 51, 66, 70]),
        127
    );
    assert_eq!(max_xor_pair(&[7]), 0);
    assert_eq!(max_xor_pair(&[]), 0);
    let mut r = Rng(0x2222_FFFF_0000_1111);
    for _ in 0..2000 {
        let hi = [4usize, 64, 1 << 30][r.range(3)];
        let nums: Vec<u32> = (0..r.range(15)).map(|_| r.range(hi) as u32).collect();
        let want = nums
            .iter()
            .flat_map(|&a| nums.iter().map(move |&b| a ^ b))
            .max()
            .unwrap_or(0);
        assert_eq!(max_xor_pair(&nums), want, "{nums:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. Maximum XOR With an Element From Array (LeetCode 1707): for each query (x, m) find max(x ^ a) over array elements a <= m, or -1.
// Approach: OFFLINE. Sort the array; sort the queries by m (keeping original positions); sweep, inserting every array element <= m into the
// trie before answering the query. Each element inserts once: O((n + q) * 31 + sort). Online alternative: store the MIN value under each node and
// refuse to descend into a child whose min > m (no sorting, queries in any order), at the cost of one extra u32 per node.
// Rust wrinkle: `sort_unstable_by_key` on an index vector, then write answers back by original index; a two-pointer over the sorted array.
// Interviewer is testing: spotting that a constraint on `a` (a <= m) is handled by processing queries in a good ORDER, not by rebuilding.
// Mistakes: answering in input order (needs rebuild per query); returning 0 instead of -1 for "no element <= m"; losing the original order.
// Follow-ups: online version with per-node min; also support deletes (counts); range-of-indices constraints (persistent trie).
// ---------------------------------------------------------------------------------------------------------------------
fn max_xor_queries(nums: &[u32], queries: &[(u32, u32)]) -> Vec<i64> {
    let mut sorted = nums.to_vec();
    sorted.sort_unstable();
    let mut order: Vec<usize> = (0..queries.len()).collect();
    order.sort_unstable_by_key(|&i| queries[i].1);
    let (mut t, mut p, mut ans) = (BitTrie::new(31), 0, vec![-1i64; queries.len()]);
    for qi in order {
        let (x, m) = queries[qi];
        while p < sorted.len() && sorted[p] <= m {
            t.insert(sorted[p]);
            p += 1;
        }
        ans[qi] = t.max_xor(x).map_or(-1, |v| v as i64);
    }
    ans
}
fn q3() {
    assert_eq!(
        max_xor_queries(&[0, 1, 2, 3, 4], &[(3, 1), (1, 3), (5, 6)]),
        vec![3, 3, 7]
    );
    assert_eq!(
        max_xor_queries(&[5, 2, 4, 6, 6, 3], &[(12, 4), (8, 1), (6, 3)]),
        vec![15, -1, 5]
    );
    let mut r = Rng(0x3333_0000_AAAA_BBBB);
    for _ in 0..2000 {
        let nums: Vec<u32> = (0..r.range(10)).map(|_| r.range(64) as u32).collect();
        let qs: Vec<(u32, u32)> = (0..1 + r.range(8))
            .map(|_| (r.range(64) as u32, r.range(70) as u32))
            .collect();
        let want: Vec<i64> = qs
            .iter()
            .map(|&(x, m)| {
                nums.iter()
                    .filter(|&&a| a <= m)
                    .map(|&a| (x ^ a) as i64)
                    .max()
                    .unwrap_or(-1)
            })
            .collect();
        assert_eq!(max_xor_queries(&nums, &qs), want);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. Maximum XOR of any non-empty subarray.
// Approach: with prefix XORs P[0] = 0, P[i] = a[0] ^ ... ^ a[i-1], the XOR of a[l..r] is P[l] ^ P[r]. So the answer is the max XOR of two
// prefix values with l < r: Q2 again. Insert P[0], then for each i query P[i] BEFORE inserting it (so l < r and the subarray is non-empty).
// O(31 n) vs O(n^2) brute force. The trick generalizes to every "XOR of a range" question.
// Rust wrinkle: running prefix kept in one `u32`; no need to materialize the prefix array.
// Interviewer is testing: recognizing the prefix-XOR identity (x ^ x = 0 cancels the shared part) and reducing to the known problem.
// Mistakes: forgetting to insert P[0] = 0 (misses subarrays starting at index 0); querying after inserting (allows the empty subarray).
// Follow-ups: print the subarray bounds (store the index in the leaf); subarrays with XOR exactly k (HashMap of prefix counts, no trie needed).
// ---------------------------------------------------------------------------------------------------------------------
fn max_xor_subarray(a: &[u32]) -> u32 {
    let mut t = BitTrie::new(31);
    t.insert(0);
    let (mut pref, mut best) = (0u32, 0u32);
    for &x in a {
        pref ^= x;
        best = best.max(t.max_xor(pref).unwrap());
        t.insert(pref);
    }
    best
}
fn q4() {
    assert_eq!(max_xor_subarray(&[8, 1, 2, 12]), 15); // 1^2^12 = 15
    assert_eq!(max_xor_subarray(&[4, 6]), 6);
    assert_eq!(max_xor_subarray(&[]), 0);
    let mut r = Rng(0x4444_ABCD_0000_5555);
    for _ in 0..2000 {
        let a: Vec<u32> = (0..r.range(14)).map(|_| r.range(1 << 12) as u32).collect();
        let mut want = 0;
        for l in 0..a.len() {
            let mut x = 0;
            for &v in &a[l..] {
                x ^= v;
                want = want.max(x);
            }
        }
        assert_eq!(max_xor_subarray(&a), want, "{a:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. Count pairs (i < j) whose XOR is in [low, high] (LeetCode 1803).
// Approach: count(high) - count(low - 1) is the standard "prefix of a range" trick; here f(k) = #pairs with xor < k, so the answer is
// f(high + 1) - f(low). f(k) per element x walks the trie by bits of k: wherever k has a 1, every number whose xor bit is 0 there is smaller
// (add its subtree COUNT), then follow the child that makes the xor bit equal to k's bit. O(bits) per query, O(n * bits) total.
// Rust wrinkle: widths: values < 2^14 and high up to 2^15 needs a trie one bit wider than the values, or the early-exit guard `k >> bits != 0`
// (k bigger than any possible XOR) which `count_xor_less` includes. Use u64 for the counts: n^2/2 pairs overflow u32.
// Interviewer is testing: turning a range into two "less than" counts, subtree counts as an aggregate, and the strict/inclusive boundary.
// Mistakes: counting equal-to-k numbers as smaller; counting j < i pairs twice (insert AFTER querying); u32 total overflow.
// Follow-ups: pairs with xor == k (HashMap); k-th smallest XOR pair (binary search on the answer + this count); persistent trie for subarray ranges.
// ---------------------------------------------------------------------------------------------------------------------
fn count_pairs_xor_in_range(a: &[u32], low: u32, high: u32) -> u64 {
    let mut t = BitTrie::new(16);
    let mut total = 0u64;
    for &x in a {
        total += t.count_xor_less(x, high + 1) - t.count_xor_less(x, low);
        t.insert(x);
    }
    total
}
fn q5() {
    assert_eq!(count_pairs_xor_in_range(&[1, 4, 2, 7], 2, 6), 6);
    assert_eq!(count_pairs_xor_in_range(&[9, 8, 4, 2, 1], 5, 14), 8);
    let mut r = Rng(0x5555_0000_C0DE_0005);
    for _ in 0..2000 {
        let a: Vec<u32> = (0..r.range(14)).map(|_| r.range(64) as u32).collect();
        let (low, high) = {
            let l = r.range(70) as u32;
            (l, l + r.range(40) as u32)
        };
        let mut want = 0u64;
        for i in 0..a.len() {
            for j in i + 1..a.len() {
                if (low..=high).contains(&(a[i] ^ a[j])) {
                    want += 1;
                }
            }
        }
        assert_eq!(
            count_pairs_xor_in_range(&a, low, high),
            want,
            "{a:?} [{low},{high}]"
        );
    }
}

fn main() {
    q2();
    println!("Q2: ok");
    q3();
    println!("Q3: ok");
    q4();
    println!("Q4: ok");
    q5();
    println!("Q5: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leetcode_examples() {
        assert_eq!(max_xor_pair(&[3, 10, 5, 25, 2, 8]), 28);
        assert_eq!(
            max_xor_queries(&[0, 1, 2, 3, 4], &[(3, 1), (1, 3), (5, 6)]),
            [3, 3, 7]
        );
        assert_eq!(max_xor_queries(&[5], &[(1, 4)]), [-1]);
        assert_eq!(count_pairs_xor_in_range(&[1, 4, 2, 7], 2, 6), 6);
    }
}
