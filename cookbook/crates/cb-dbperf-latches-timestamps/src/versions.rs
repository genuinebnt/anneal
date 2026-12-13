//! Which version does a snapshot see? A linked chain walked newest first, against a sorted array searched by binary search.

pub struct Node {
    pub ts: u64,
    pub val: u64,
    pub next: Option<Box<Node>>,
}

#[derive(Default)]
pub struct ListChain {
    head: Option<Box<Node>>,
}

impl ListChain {
    pub fn push(&mut self, ts: u64, val: u64) {
        let old = self.head.take();
        self.head = Some(Box::new(Node { ts, val, next: old }));
    }
    /// The newest version with `ts <= snapshot`.
    pub fn visible(&self, snapshot: u64) -> Option<u64> {
        let mut n = self.head.as_deref();
        while let Some(x) = n {
            if x.ts <= snapshot {
                return Some(x.val);
            }
            n = x.next.as_deref();
        }
        None
    }
}

#[derive(Default)]
pub struct VecChain {
    v: Vec<(u64, u64)>, // ascending ts
}

impl VecChain {
    pub fn push(&mut self, ts: u64, val: u64) {
        assert!(self.v.last().map_or(true, |l| l.0 < ts));
        self.v.push((ts, val));
    }
    pub fn visible(&self, snapshot: u64) -> Option<u64> {
        let i = self.v.partition_point(|e| e.0 <= snapshot);
        if i == 0 {
            None
        } else {
            Some(self.v[i - 1].1)
        }
    }
    pub fn len(&self) -> usize {
        self.v.len()
    }
    pub fn is_empty(&self) -> bool {
        self.v.is_empty()
    }
}
