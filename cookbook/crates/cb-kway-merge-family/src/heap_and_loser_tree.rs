//! Part 1: a binary-heap merge and a loser (tournament) tree, both counting comparisons between two REAL keys.
//!
//! The heap needs about 2 log k comparisons per output: compare the two children, then the better child with the parent.
//! The loser tree needs about log k, because each node remembers who LOST the match there. After a source advances, it
//! replays only its own leaf-to-root path.

fn less(a: &(u32, usize), b: &(u32, usize), c: &mut u64) -> bool {
    *c += 1;
    a < b // (value, source index): ties go to the lower source, so the merge is stable
}

fn sift_down(h: &mut [(u32, usize)], mut i: usize, c: &mut u64) {
    loop {
        let l = 2 * i + 1;
        if l >= h.len() {
            break;
        }
        let mut m = l;
        if l + 1 < h.len() && less(&h[l + 1], &h[l], c) {
            m = l + 1;
        }
        if less(&h[m], &h[i], c) {
            h.swap(m, i);
            i = m;
        } else {
            break;
        }
    }
}

/// Binary-heap merge with "replace top" (one sift per output, not pop+push). Returns (output, comparisons).
pub fn heap_merge(lists: &[Vec<u32>]) -> (Vec<u32>, u64) {
    let mut c = 0;
    let mut pos = vec![0usize; lists.len()];
    let mut heap: Vec<(u32, usize)> = lists
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.is_empty())
        .map(|(i, l)| (l[0], i))
        .collect();
    for i in (0..heap.len() / 2).rev() {
        sift_down(&mut heap, i, &mut c);
    }
    let mut out = Vec::new();
    while !heap.is_empty() {
        let (v, s) = heap[0];
        out.push(v);
        pos[s] += 1;
        if pos[s] < lists[s].len() {
            heap[0] = (lists[s][pos[s]], s);
        } else {
            let last = heap.pop().unwrap();
            if !heap.is_empty() {
                heap[0] = last;
            }
        }
        sift_down(&mut heap, 0, &mut c);
    }
    (out, c)
}

type Head = Option<(u32, usize)>; // None = exhausted = +infinity

fn beats(h: &[Head], a: usize, b: usize, c: &mut u64) -> bool {
    match (h[a], h[b]) {
        (Some(x), Some(y)) => {
            *c += 1;
            x < y
        }
        (Some(_), None) => true, // sentinel: free, no real key compared
        _ => false,
    }
}

/// Loser tree over K = next_pow2(k) leaves. `tree[node]` holds the LOSER of the match at that node; the overall winner
/// is carried separately. After the winner's source advances, only its path to the root is replayed.
struct LoserTree {
    heads: Vec<Head>,
    tree: Vec<usize>,
    winner: usize,
    k: usize,
}

impl LoserTree {
    fn new(lists: &[Vec<u32>], c: &mut u64) -> Self {
        let k = lists.len().next_power_of_two().max(1);
        let mut heads: Vec<Head> = vec![None; k];
        for (i, l) in lists.iter().enumerate() {
            heads[i] = l.first().map(|&v| (v, i));
        }
        let mut t = LoserTree {
            heads,
            tree: vec![0; k],
            winner: 0,
            k,
        };
        t.winner = t.build(1, c);
        t
    }
    fn build(&mut self, node: usize, c: &mut u64) -> usize {
        if node >= self.k {
            return node - self.k;
        }
        let (a, b) = (self.build(2 * node, c), self.build(2 * node + 1, c));
        if beats(&self.heads, a, b, c) {
            self.tree[node] = b;
            a
        } else {
            self.tree[node] = a;
            b
        }
    }
    /// Replace the winner's head with `next` and replay its root path.
    fn replace(&mut self, next: Head, c: &mut u64) {
        self.heads[self.winner] = next;
        let mut cur = self.winner;
        let mut node = (self.k + cur) / 2;
        while node >= 1 {
            if beats(&self.heads, self.tree[node], cur, c) {
                std::mem::swap(&mut self.tree[node], &mut cur);
            }
            node /= 2;
        }
        self.winner = cur;
    }
}

pub fn loser_tree_merge(lists: &[Vec<u32>]) -> (Vec<u32>, u64) {
    let mut c = 0;
    let mut t = LoserTree::new(lists, &mut c);
    let mut pos = vec![0usize; lists.len()];
    let mut out = Vec::new();
    while let Some((v, s)) = t.heads[t.winner] {
        out.push(v);
        pos[s] += 1;
        let next = lists[s].get(pos[s]).map(|&x| (x, s));
        t.replace(next, &mut c);
    }
    (out, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_list_and_no_lists() {
        assert_eq!(heap_merge(&[vec![1, 2, 3]]).0, vec![1, 2, 3]);
        assert_eq!(loser_tree_merge(&[vec![1, 2, 3]]).0, vec![1, 2, 3]);
        assert!(heap_merge(&[]).0.is_empty());
        assert!(loser_tree_merge(&[vec![], vec![]]).0.is_empty());
    }

    #[test]
    fn ties_go_to_the_lower_source() {
        let mut c = 0;
        assert!(less(&(5, 0), &(5, 1), &mut c));
        assert!(!less(&(5, 1), &(5, 0), &mut c));
        assert_eq!(c, 2, "every call counts one comparison");
    }
}
