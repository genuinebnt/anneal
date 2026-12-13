//! Postings: the sorted list of series ids that carry one label pair. Everything the query layer does is set algebra on these lists.

/// Intersection of two sorted lists. When one is much shorter, each of its elements is looked up in the other by galloping (doubling
/// steps, then a binary search), which costs `|small| * log(|large| / |small|)` instead of `|small| + |large|`.
pub fn intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (s, l) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(s.len());
    if l.len() >= 16 * s.len().max(1) {
        let mut from = 0;
        for &x in s {
            from = gallop(l, from, x);
            if from == l.len() {
                break;
            }
            if l[from] == x {
                out.push(x);
                from += 1;
            }
        }
    } else {
        let (mut i, mut j) = (0, 0);
        while i < s.len() && j < l.len() {
            match s[i].cmp(&l[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    out.push(s[i]);
                    i += 1;
                    j += 1;
                }
            }
        }
    }
    out
}

/// First index `>= from` whose element is `>= x` (or `l.len()`).
pub fn gallop(l: &[u32], from: usize, x: u32) -> usize {
    let mut step = 1;
    let mut lo = from;
    let mut hi = from;
    while hi < l.len() && l[hi] < x {
        lo = hi + 1;
        hi += step;
        step *= 2;
    }
    let hi = hi.min(l.len());
    lo + l[lo..hi].partition_point(|&v| v < x)
}

pub fn union(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// `a` without the elements of `b`.
pub fn difference(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut j = 0;
    for &x in a {
        j = gallop(b, j, x);
        if j < b.len() && b[j] == x {
            j += 1;
        } else {
            out.push(x);
        }
    }
    out
}

/// Intersect many lists, shortest first: the running result can only shrink, so starting from the shortest keeps every step cheap.
pub fn intersect_many(mut lists: Vec<Vec<u32>>) -> Vec<u32> {
    lists.sort_by_key(|l| l.len());
    let mut it = lists.into_iter();
    let mut acc = it.next().unwrap_or_default();
    for l in it {
        if acc.is_empty() {
            break;
        }
        acc = intersect(&acc, &l);
    }
    acc
}

/// Union of many lists. Folding pairwise would copy the growing result once per list (quadratic when a regex matches thousands of
/// values), so concatenate and sort once instead.
pub fn union_many(mut lists: Vec<Vec<u32>>) -> Vec<u32> {
    if lists.len() == 1 {
        return lists.pop().unwrap();
    }
    let mut all: Vec<u32> = lists.into_iter().flatten().collect();
    all.sort_unstable();
    all.dedup();
    all
}

// ---- compressed form ---------------------------------------------------------------------------------------------------------------

/// Ids per block. A skip entry is kept for each block, so a seek reads at most one block.
pub const BLOCK: usize = 128;

/// Delta-varint postings with skip pointers. Each block starts with its first id as an absolute varint, then the gaps to the following
/// ids. Small gaps (dense postings) take one byte; the first id of each block is what the skip table points at.
#[derive(Clone, Debug, PartialEq)]
pub struct Compressed {
    bytes: Vec<u8>,
    len: usize,
    /// (first id, byte offset) of every block after the first; block 0 starts at offset 0, so a list of one block carries no table
    skips: Vec<(u32, usize)>,
}

fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v & 0x7F) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(b: &[u8], at: &mut usize) -> u32 {
    let mut v = 0u32;
    let mut shift = 0;
    loop {
        let byte = b[*at];
        *at += 1;
        v |= ((byte & 0x7F) as u32) << shift;
        if byte < 0x80 {
            return v;
        }
        shift += 7;
    }
}

impl Compressed {
    pub fn encode(ids: &[u32]) -> Compressed {
        debug_assert!(ids.windows(2).all(|w| w[0] < w[1]), "postings must be strictly increasing");
        let mut bytes = Vec::new();
        let mut skips = Vec::new();
        for (i, chunk) in ids.chunks(BLOCK).enumerate() {
            if i > 0 {
                skips.push((chunk[0], bytes.len()));
            }
            put_varint(&mut bytes, chunk[0]);
            for w in chunk.windows(2) {
                put_varint(&mut bytes, w[1] - w[0]);
            }
        }
        Compressed { bytes, len: ids.len(), skips }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn encoded_bytes(&self) -> usize {
        self.bytes.len() + self.skips.len() * 8
    }

    pub fn decode(&self) -> Vec<u32> {
        let mut c = self.cursor();
        let mut out = Vec::with_capacity(self.len);
        while let Some(x) = c.next() {
            out.push(x);
        }
        out
    }

    pub fn cursor(&self) -> Cursor<'_> {
        Cursor { c: self, block: 0, at: 0, left_in_block: 0, cur: None, started: false, consumed: 0, steps: 0 }
    }
}

/// A forward cursor over compressed postings with `seek`.
pub struct Cursor<'a> {
    c: &'a Compressed,
    block: usize,
    at: usize,
    left_in_block: usize,
    cur: Option<u32>,
    started: bool,
    consumed: usize,
    steps: usize,
}

impl Cursor<'_> {
    /// How many ids this cursor has decoded so far: the cost a seek is supposed to keep small.
    pub fn steps(&self) -> usize {
        self.steps
    }

    fn block_len(&self, block: usize) -> usize {
        if (block + 1) * BLOCK <= self.c.len { BLOCK } else { self.c.len - block * BLOCK }
    }

    fn enter_block(&mut self, block: usize) -> u32 {
        self.block = block;
        self.at = if block == 0 { 0 } else { self.c.skips[block - 1].1 };
        let first = get_varint(&self.c.bytes, &mut self.at);
        self.steps += 1;
        self.left_in_block = self.block_len(block) - 1;
        self.consumed = block * BLOCK + 1;
        self.cur = Some(first);
        first
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<u32> {
        if !self.started {
            self.started = true;
            if self.c.len == 0 {
                return None;
            }
            return Some(self.enter_block(0));
        }
        let cur = self.cur?;
        if self.left_in_block > 0 {
            let d = get_varint(&self.c.bytes, &mut self.at);
            self.steps += 1;
            self.left_in_block -= 1;
            self.consumed += 1;
            self.cur = Some(cur + d);
        } else if self.block < self.c.skips.len() {
            self.enter_block(self.block + 1);
        } else {
            self.cur = None;
        }
        self.cur
    }

    /// The first id `>= target` at or after the cursor, moving the cursor there. Uses the skip table to jump over whole blocks.
    pub fn seek(&mut self, target: u32) -> Option<u32> {
        if !self.started {
            self.next();
        }
        if self.cur? >= target {
            return self.cur;
        }
        // the last block whose first id is <= target (block 0 when no later block starts that low), if it is ahead of the current block
        let b = self.c.skips.partition_point(|&(first, _)| first <= target);
        if b > self.block {
            self.enter_block(b);
            if self.cur? >= target {
                return self.cur;
            }
        }
        while let Some(x) = self.next() {
            if x >= target {
                return Some(x);
            }
        }
        None
    }
}

/// Intersect compressed lists with a seek-driven merge: the shortest list drives, the others seek.
pub fn intersect_compressed(lists: &[&Compressed]) -> Vec<u32> {
    if lists.is_empty() || lists.iter().any(|l| l.is_empty()) {
        return Vec::new();
    }
    let mut order: Vec<&Compressed> = lists.to_vec();
    order.sort_by_key(|l| l.len());
    let mut cursors: Vec<Cursor> = order.iter().map(|l| l.cursor()).collect();
    let mut out = Vec::new();
    let mut want = match cursors[0].next() {
        Some(x) => x,
        None => return out,
    };
    'outer: loop {
        let mut all = true;
        for c in cursors.iter_mut() {
            match c.seek(want) {
                None => break 'outer,
                Some(x) if x > want => {
                    want = x;
                    all = false;
                    break;
                }
                Some(_) => {}
            }
        }
        if all {
            out.push(want);
            match cursors[0].next() {
                Some(x) => want = x,
                None => break,
            }
        }
    }
    out
}
