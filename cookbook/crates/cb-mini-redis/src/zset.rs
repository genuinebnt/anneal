//! Stage 4, the sorted set. A skip list with spans keeps members ordered by (score, member), and a hash map
//! gives O(1) ZSCORE. The spans let ZRANK and ZRANGE by index sum jump lengths on the way down, instead of
//! walking level 0. This is the design of Redis' own `zskiplist`.

use std::collections::HashMap;

use crate::protocol::B;

const NIL: usize = usize::MAX;
const MAXL: usize = 32;

#[derive(Clone)]
struct ZNode {
    member: B,
    score: f64,
    next: Vec<usize>, // next[l] = successor at level l
    span: Vec<usize>, // span[l] = how many level-0 steps that link jumps over (this is what makes rank O(log n))
}

/// Arena skip list ordered by (score, member). Node 0 is the head sentinel. Same design as Redis' `zskiplist`:
/// `span` lets `rank` and `get_by_rank` sum jump lengths on the way down instead of walking level 0.
#[derive(Clone)]
pub(crate) struct SkipList {
    nodes: Vec<ZNode>,
    free: Vec<usize>,
    pub(crate) level: usize,
    len: usize,
    rng: u64,
}

impl Default for SkipList {
    fn default() -> Self {
        let head = ZNode {
            member: vec![],
            score: 0.0,
            next: vec![NIL; MAXL],
            span: vec![0; MAXL],
        };
        SkipList {
            nodes: vec![head],
            free: vec![],
            level: 1,
            len: 0,
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl SkipList {
    fn random_level(&mut self) -> usize {
        let mut l = 1;
        while l < MAXL {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            if (self.rng >> 33) & 3 != 0 {
                break; // promote with p = 1/4, Redis' ZSKIPLIST_P
            }
            l += 1;
        }
        l
    }

    fn before(&self, i: usize, score: f64, member: &[u8]) -> bool {
        let n = &self.nodes[i];
        n.score < score || (n.score == score && n.member.as_slice() < member)
    }

    fn insert(&mut self, score: f64, member: B) {
        let (mut update, mut rank, mut x) = ([0usize; MAXL], [0usize; MAXL], 0usize);
        for i in (0..self.level).rev() {
            rank[i] = if i == self.level - 1 { 0 } else { rank[i + 1] };
            loop {
                let nx = self.nodes[x].next[i];
                if nx != NIL && self.before(nx, score, &member) {
                    rank[i] += self.nodes[x].span[i];
                    x = nx;
                } else {
                    break;
                }
            }
            update[i] = x;
        }
        let lvl = self.random_level();
        if lvl > self.level {
            for i in self.level..lvl {
                rank[i] = 0;
                update[i] = 0;
                self.nodes[0].span[i] = self.len;
            }
            self.level = lvl;
        }
        let node = ZNode {
            member,
            score,
            next: vec![NIL; lvl],
            span: vec![0; lvl],
        };
        let idx = match self.free.pop() {
            Some(f) => {
                self.nodes[f] = node;
                f
            }
            None => {
                self.nodes.push(node);
                self.nodes.len() - 1
            }
        };
        for i in 0..lvl {
            let u = update[i];
            self.nodes[idx].next[i] = self.nodes[u].next[i];
            self.nodes[u].next[i] = idx;
            self.nodes[idx].span[i] = self.nodes[u].span[i] - (rank[0] - rank[i]);
            self.nodes[u].span[i] = (rank[0] - rank[i]) + 1;
        }
        for (i, &u) in update.iter().enumerate().take(self.level).skip(lvl) {
            self.nodes[u].span[i] += 1; // lanes that pass over the new node get one step longer
        }
        self.len += 1;
    }

    fn delete(&mut self, score: f64, member: &[u8]) -> bool {
        let (mut update, mut x) = ([0usize; MAXL], 0usize);
        for i in (0..self.level).rev() {
            loop {
                let nx = self.nodes[x].next[i];
                if nx != NIL && self.before(nx, score, member) {
                    x = nx;
                } else {
                    break;
                }
            }
            update[i] = x;
        }
        let t = self.nodes[x].next[0];
        if t == NIL || self.nodes[t].score != score || self.nodes[t].member != member {
            return false;
        }
        for (i, &u) in update.iter().enumerate().take(self.level) {
            if self.nodes[u].next[i] == t {
                // add before subtracting: the last node on a lane has span 0
                self.nodes[u].span[i] = self.nodes[u].span[i] + self.nodes[t].span[i] - 1;
                self.nodes[u].next[i] = self.nodes[t].next[i];
            } else {
                self.nodes[u].span[i] -= 1;
            }
        }
        while self.level > 1 && self.nodes[0].next[self.level - 1] == NIL {
            self.level -= 1;
        }
        self.nodes[t] = ZNode {
            member: vec![],
            score: 0.0,
            next: vec![],
            span: vec![],
        };
        self.free.push(t);
        self.len -= 1;
        true
    }

    /// 0-based rank of (score, member), summing spans on the way down.
    fn rank(&self, score: f64, member: &[u8]) -> Option<usize> {
        let (mut rank, mut x) = (0, 0);
        for i in (0..self.level).rev() {
            loop {
                let nx = self.nodes[x].next[i];
                if nx != NIL && {
                    let n = &self.nodes[nx];
                    n.score < score || (n.score == score && n.member.as_slice() <= member)
                } {
                    rank += self.nodes[x].span[i];
                    x = nx;
                } else {
                    break;
                }
            }
            if x != 0 && self.nodes[x].member == member {
                return Some(rank - 1);
            }
        }
        None
    }

    fn get_by_rank(&self, r: usize) -> Option<usize> {
        let (target, mut seen, mut x) = (r + 1, 0, 0);
        for i in (0..self.level).rev() {
            loop {
                let nx = self.nodes[x].next[i];
                if nx != NIL && seen + self.nodes[x].span[i] <= target {
                    seen += self.nodes[x].span[i];
                    x = nx;
                } else {
                    break;
                }
            }
            if seen == target {
                return Some(x);
            }
        }
        None
    }

    /// First node with score >= min (or > min when exclusive); NIL if none.
    fn first_from(&self, min: f64, excl: bool) -> usize {
        let mut x = 0;
        for i in (0..self.level).rev() {
            loop {
                let nx = self.nodes[x].next[i];
                if nx != NIL
                    && (if excl {
                        self.nodes[nx].score <= min
                    } else {
                        self.nodes[nx].score < min
                    })
                {
                    x = nx;
                } else {
                    break;
                }
            }
        }
        self.nodes[x].next[0]
    }

    /// Structural self-check used by the tests: level-0 order, and every span equals the real distance.
    pub(crate) fn check(&self) {
        let mut pos = vec![usize::MAX; self.nodes.len()];
        let (mut x, mut n) = (self.nodes[0].next[0], 0);
        while x != NIL {
            pos[x] = n;
            n += 1;
            let nx = self.nodes[x].next[0];
            assert!(nx == NIL || !self.before(nx, self.nodes[x].score, &self.nodes[x].member));
            x = nx;
        }
        assert_eq!(n, self.len);
        for l in 0..self.level {
            let mut x = 0;
            while self.nodes[x].next[l] != NIL {
                let nx = self.nodes[x].next[l];
                let from = if x == 0 { 0 } else { pos[x] + 1 };
                assert_eq!(
                    pos[nx] + 1 - from,
                    self.nodes[x].span[l],
                    "span at level {l}"
                );
                x = nx;
            }
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct ZSet {
    pub(crate) dict: HashMap<B, f64>, // member -> score for O(1) ZSCORE; the skip list answers order and rank
    pub(crate) sl: SkipList,
}

impl ZSet {
    pub(crate) fn len(&self) -> usize {
        self.dict.len()
    }
    /// true if the member is new
    pub(crate) fn add(&mut self, m: &[u8], score: f64) -> bool {
        match self.dict.insert(m.to_vec(), score) {
            Some(old) if old == score => false,
            Some(old) => {
                self.sl.delete(old, m);
                self.sl.insert(score, m.to_vec());
                false
            }
            None => {
                self.sl.insert(score, m.to_vec());
                true
            }
        }
    }
    pub(crate) fn remove(&mut self, m: &[u8]) -> bool {
        match self.dict.remove(m) {
            Some(s) => self.sl.delete(s, m),
            None => false,
        }
    }
    pub(crate) fn rank(&self, m: &[u8], rev: bool) -> Option<usize> {
        let r = self.sl.rank(*self.dict.get(m)?, m)?;
        Some(if rev { self.len() - 1 - r } else { r })
    }
    fn walk(&self, mut x: usize, mut n: usize) -> Vec<(B, f64)> {
        let mut out = Vec::new();
        while x != NIL && n > 0 {
            out.push((self.sl.nodes[x].member.clone(), self.sl.nodes[x].score));
            x = self.sl.nodes[x].next[0];
            n -= 1;
        }
        out
    }
    /// inclusive 0-based indices in output order
    pub(crate) fn range(&self, start: usize, stop: usize, rev: bool) -> Vec<(B, f64)> {
        let (a, b) = if rev {
            (self.len() - 1 - stop, self.len() - 1 - start)
        } else {
            (start, stop)
        };
        let mut v = self.walk(self.sl.get_by_rank(a).unwrap_or(NIL), b - a + 1);
        if rev {
            v.reverse();
        }
        v
    }
    pub(crate) fn range_by_score(&self, min: (f64, bool), max: (f64, bool)) -> Vec<(B, f64)> {
        let mut out = Vec::new();
        let mut x = self.sl.first_from(min.0, min.1);
        while x != NIL {
            let n = &self.sl.nodes[x];
            if n.score > max.0 || (max.1 && n.score == max.0) {
                break;
            }
            out.push((n.member.clone(), n.score));
            x = n.next[0];
        }
        out
    }
    pub(crate) fn items(&self) -> Vec<(B, f64)> {
        self.walk(self.sl.nodes[0].next[0], usize::MAX)
    }
}

/// Redis prints scores with %.17g; integral values print without a decimal point.
pub(crate) fn fmt_score(s: f64) -> String {
    if s == f64::INFINITY {
        "inf".into()
    } else if s == f64::NEG_INFINITY {
        "-inf".into()
    } else {
        format!("{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_scores_are_ordered_by_member_and_ranks_count_from_zero() {
        let mut z = ZSet::default();
        z.add(b"b", 1.0);
        z.add(b"a", 1.0);
        z.add(b"c", 0.0);
        let order: Vec<B> = z.items().into_iter().map(|(m, _)| m).collect();
        assert_eq!(order, vec![b"c".to_vec(), b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(z.rank(b"a", false), Some(1));
        assert_eq!(z.rank(b"c", true), Some(2));
        assert!(!z.add(b"a", 1.0), "same member, same score: nothing new");
        assert!(z.remove(b"a") && z.rank(b"a", false).is_none());
    }

    #[test]
    fn score_ranges_honour_exclusive_bounds() {
        let mut z = ZSet::default();
        for (i, m) in ["one", "two", "three", "four", "five"].iter().enumerate() {
            z.add(m.as_bytes(), (i + 1) as f64);
        }
        let got: Vec<f64> = z
            .range_by_score((2.0, true), (4.0, false))
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        assert_eq!(got, vec![3.0, 4.0]);
        assert_eq!(fmt_score(3.0), "3");
        assert_eq!(fmt_score(f64::NEG_INFINITY), "-inf");
    }
}
