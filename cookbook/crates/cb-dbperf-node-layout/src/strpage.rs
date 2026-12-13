//! A 4 KiB-style slotted page of sorted string keys, searched three ways. All return like `slice::binary_search`:
//! `Ok(slot)` if found, `Err(slot)` for the insert position.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Full keys, binary search by comparing whole keys.
    Plain,
    /// The common prefix stored once; keys store only suffixes.
    Prefix,
    /// Prefix truncation plus 16 sampled 4-byte heads that narrow the range first.
    PrefixHints,
}

pub struct Page {
    kind: Kind,
    prefix_len: usize,
    data: Vec<u8>,       // [prefix][key or suffix bytes ...]
    slots: Vec<(u16, u16)>, // (offset, length) of each stored key or suffix
    hints: Vec<u32>,     // heads of slots 0, stride, 2*stride, ...
    stride: usize,
}

fn common_prefix(keys: &[Vec<u8>]) -> usize {
    match (keys.first(), keys.last()) {
        (Some(a), Some(b)) => a.iter().zip(b).take_while(|(x, y)| x == y).count(),
        _ => 0,
    }
}

/// First four bytes after `skip`, zero padded, as a big-endian integer: integer order agrees with byte order for the
/// zero-padded form, and a smaller head always means a smaller (or equal-prefix) key.
fn head(key: &[u8]) -> u32 {
    let mut b = [0u8; 4];
    let n = key.len().min(4);
    b[..n].copy_from_slice(&key[..n]);
    u32::from_be_bytes(b)
}

impl Page {
    /// `keys` must be sorted and distinct.
    pub fn build(keys: &[Vec<u8>], kind: Kind) -> Page {
        let prefix_len = if kind == Kind::Plain { 0 } else { common_prefix(keys) };
        let mut data = Vec::new();
        if let Some(k) = keys.first() {
            data.extend_from_slice(&k[..prefix_len]);
        }
        let mut slots = Vec::with_capacity(keys.len());
        for k in keys {
            slots.push((data.len() as u16, (k.len() - prefix_len) as u16));
            data.extend_from_slice(&k[prefix_len..]);
        }
        let stride = (keys.len() / 16).max(1);
        let hints = if kind == Kind::PrefixHints {
            (0..keys.len()).step_by(stride).map(|i| head(&keys[i][prefix_len..])).collect()
        } else {
            vec![]
        };
        Page { kind, prefix_len, data, slots, hints, stride }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn bytes(&self) -> usize {
        self.data.len() + self.slots.len() * 4 + self.hints.len() * 4
    }

    #[inline(always)]
    fn key(&self, i: usize) -> &[u8] {
        let (o, l) = self.slots[i];
        &self.data[o as usize..o as usize + l as usize]
    }

    /// Binary search the suffix `t` over slots `lo..hi`.
    fn bsearch(&self, t: &[u8], mut lo: usize, mut hi: usize) -> Result<usize, usize> {
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.key(mid).cmp(t) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }

    pub fn search(&self, target: &[u8]) -> Result<usize, usize> {
        let n = self.slots.len();
        if n == 0 {
            return Err(0);
        }
        let p = self.prefix_len;
        if p > 0 {
            let pre = &self.data[..p];
            let m = target.len().min(p);
            match target[..m].cmp(&pre[..m]) {
                std::cmp::Ordering::Less => return Err(0),
                std::cmp::Ordering::Greater => return Err(n),
                std::cmp::Ordering::Equal if target.len() < p => return Err(0), // a proper prefix of the prefix sorts first
                _ => {}
            }
        }
        let t = &target[p..];
        if self.kind != Kind::PrefixHints {
            return self.bsearch(t, 0, n);
        }
        let h = head(t);
        let a = self.hints.partition_point(|&x| x < h);
        let b = self.hints.partition_point(|&x| x <= h);
        let lo = if a == 0 { 0 } else { (a - 1) * self.stride + 1 };
        let hi = if b < self.hints.len() { b * self.stride } else { n };
        self.bsearch(t, lo, hi.max(lo))
    }
}
