//! Part 3: the merge at work. External-sort passes with block buffers and IO counts, LSM compaction (newest wins,
//! tombstones dropped only at the bottom level), and k sorted linked lists merged by pairwise rounds.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::kmerge::kmerge;

/// A run on "disk": we count block reads when the reader's buffer of `b` elements runs dry.
struct RunReader<'a> {
    data: &'a [u32],
    pos: usize,
    buffered_until: usize,
    b: usize,
    reads: u64,
}

impl<'a> RunReader<'a> {
    fn new(data: &'a [u32], b: usize) -> Self {
        RunReader {
            data,
            pos: 0,
            buffered_until: 0,
            b,
            reads: 0,
        }
    }
    fn peek(&mut self) -> Option<u32> {
        if self.pos >= self.data.len() {
            return None;
        }
        if self.pos == self.buffered_until {
            self.buffered_until = (self.pos + self.b).min(self.data.len());
            self.reads += 1; // one block IO
        }
        Some(self.data[self.pos])
    }
}

/// One merge pass of up to `fan_in` runs at a time. Returns (new runs, block reads, block writes).
pub(crate) fn merge_pass(runs: &[Vec<u32>], fan_in: usize, b: usize) -> (Vec<Vec<u32>>, u64, u64) {
    let (mut reads, mut writes) = (0, 0);
    let mut next = Vec::new();
    for group in runs.chunks(fan_in) {
        let mut rd: Vec<RunReader> = group.iter().map(|r| RunReader::new(r, b)).collect();
        let mut out = Vec::new();
        loop {
            let mut best: Option<(u32, usize)> = None;
            for (i, r) in rd.iter_mut().enumerate() {
                if let Some(v) = r.peek()
                    && best.is_none_or(|(bv, _)| v < bv)
                {
                    best = Some((v, i));
                }
            }
            let Some((v, i)) = best else { break };
            rd[i].pos += 1;
            out.push(v);
        }
        reads += rd.iter().map(|r| r.reads).sum::<u64>();
        writes += out.len().div_ceil(b) as u64; // output buffer flushed block by block
        next.push(out);
    }
    (next, reads, writes)
}

pub fn external_sort(mut runs: Vec<Vec<u32>>, fan_in: usize, b: usize) -> (Vec<u32>, usize, u64) {
    let (mut passes, mut io) = (0, 0);
    while runs.len() > 1 {
        let (n, r, w) = merge_pass(&runs, fan_in, b);
        runs = n;
        passes += 1;
        io += r + w;
    }
    (runs.pop().unwrap_or_default(), passes, io)
}

pub type Kv = (u32, Option<u32>); // key, value (None = tombstone)

/// `levels[0]` is the NEWEST run; each run sorted by unique key. Newest wins; tombstones are dropped only when
/// compacting into the bottom level (otherwise they must survive to shadow older data in deeper levels).
pub fn lsm_compact(levels: &[Vec<Kv>], bottom: bool) -> Vec<Kv> {
    #[derive(Clone, Copy)]
    struct ByKey(Kv);
    impl PartialEq for ByKey {
        fn eq(&self, o: &Self) -> bool {
            self.0.0 == o.0.0
        }
    }
    impl Eq for ByKey {}
    impl PartialOrd for ByKey {
        fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for ByKey {
        fn cmp(&self, o: &Self) -> Ordering {
            self.0.0.cmp(&o.0.0)
        }
    }
    let mut out: Vec<Kv> = Vec::new();
    for ByKey(kv) in kmerge(levels.iter().map(|l| l.iter().map(|&x| ByKey(x)))) {
        if out.last().is_some_and(|l| l.0 == kv.0) {
            continue; // an equal key from an older (higher index) run: shadowed
        }
        out.push(kv);
    }
    if bottom {
        out.retain(|kv| kv.1.is_some());
    }
    out
}

pub(crate) fn lsm_oracle(levels: &[Vec<Kv>], bottom: bool) -> Vec<Kv> {
    let mut m: HashMap<u32, Option<u32>> = HashMap::new();
    for l in levels.iter().rev() {
        for &(k, v) in l {
            m.insert(k, v); // later (newer) insert overwrites
        }
    }
    let mut v: Vec<Kv> = m
        .into_iter()
        .filter(|kv| !bottom || kv.1.is_some())
        .collect();
    v.sort();
    v
}

type List = Option<Box<Node>>;
pub(crate) struct Node {
    val: u32,
    next: List,
}
pub(crate) fn to_list(v: &[u32]) -> List {
    v.iter()
        .rev()
        .fold(None, |next, &val| Some(Box::new(Node { val, next })))
}
pub(crate) fn from_list(mut l: &List) -> Vec<u32> {
    let mut v = Vec::new();
    while let Some(n) = l {
        v.push(n.val);
        l = &n.next;
    }
    v
}
fn merge2(mut a: List, mut b: List) -> List {
    let mut head = None;
    let mut tail = &mut head;
    loop {
        let take_a = match (&a, &b) {
            (None, None) => break,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(x), Some(y)) => x.val <= y.val,
        };
        let src = if take_a { &mut a } else { &mut b };
        let mut node = src.take().unwrap();
        *src = node.next.take();
        *tail = Some(node);
        tail = &mut tail.as_mut().unwrap().next;
    }
    head
}

/// Divide and conquer: log2(k) rounds of pairwise merges = O(N log k) like the heap, but relinks nodes in place.
pub(crate) fn merge_k_lists(mut lists: Vec<List>) -> List {
    while lists.len() > 1 {
        let mut next = Vec::new();
        let mut it = lists.into_iter();
        while let Some(a) = it.next() {
            next.push(merge2(a, it.next().unwrap_or(None)));
        }
        lists = next;
    }
    lists.pop().unwrap_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_run_needs_no_pass() {
        let (out, passes, io) = external_sort(vec![vec![1, 2, 3]], 2, 2);
        assert_eq!((out, passes, io), (vec![1, 2, 3], 0, 0));
    }

    #[test]
    fn a_tombstone_alone_at_the_bottom_disappears() {
        assert!(lsm_compact(&[vec![(7, None)]], true).is_empty());
        assert_eq!(lsm_compact(&[vec![(7, None)]], false), vec![(7, None)]);
    }

    #[test]
    fn linked_lists_round_trip_and_merge() {
        let merged = merge_k_lists(vec![to_list(&[1, 4]), None, to_list(&[2, 3])]);
        assert_eq!(from_list(&merged), vec![1, 2, 3, 4]);
        assert!(merge_k_lists(vec![]).is_none());
    }
}
