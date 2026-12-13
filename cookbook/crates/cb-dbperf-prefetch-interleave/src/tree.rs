//! A binary search tree built by inserting keys in random order into an arena, so nodes are scattered in memory and a
//! lookup takes about 30 dependent cache misses (a random BST has expected depth about 1.39 log2 n). It stands in for any
//! pointer structure: a B-tree with small fan-out, a chained hash bucket, a skip list, a version chain.

use crate::prefetch::prefetch;

const NIL: u32 = u32::MAX;

#[derive(Clone, Copy)]
#[repr(C)]
struct Node {
    key: u64,
    left: u32,
    right: u32,
}

pub struct Tree {
    nodes: Vec<Node>,
    root: u32,
}

impl Tree {
    /// Inserts `keys` in the given order (distinct keys; duplicates are ignored).
    pub fn build(keys: &[u64]) -> Tree {
        let mut t = Tree { nodes: Vec::with_capacity(keys.len()), root: NIL };
        for &k in keys {
            t.insert(k);
        }
        t
    }
    fn insert(&mut self, key: u64) {
        let new = self.nodes.len() as u32;
        if self.root == NIL {
            self.nodes.push(Node { key, left: NIL, right: NIL });
            self.root = new;
            return;
        }
        let mut cur = self.root;
        loop {
            let n = self.nodes[cur as usize];
            if key == n.key {
                return;
            }
            let next = if key < n.key { n.left } else { n.right };
            if next == NIL {
                self.nodes.push(Node { key, left: NIL, right: NIL });
                if key < n.key {
                    self.nodes[cur as usize].left = new;
                } else {
                    self.nodes[cur as usize].right = new;
                }
                return;
            }
            cur = next;
        }
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    /// Depth of the deepest node, for the report.
    pub fn depth(&self) -> usize {
        let mut best = 0;
        let mut stack = vec![(self.root, 1usize)];
        while let Some((n, d)) = stack.pop() {
            if n == NIL {
                continue;
            }
            best = best.max(d);
            stack.push((self.nodes[n as usize].left, d + 1));
            stack.push((self.nodes[n as usize].right, d + 1));
        }
        best
    }

    #[inline(always)]
    pub fn contains(&self, key: u64) -> bool {
        let mut cur = self.root;
        while cur != NIL {
            let n = &self.nodes[cur as usize];
            if key == n.key {
                return true;
            }
            cur = if key < n.key { n.left } else { n.right };
        }
        false
    }
}

pub fn lookup_plain(t: &Tree, keys: &[u64], out: &mut Vec<bool>) {
    out.clear();
    out.extend(keys.iter().map(|&k| t.contains(k)));
}

/// AMAC: `g` lookups in flight. A state is the query index and the node it will examine next (already prefetched).
pub fn lookup_amac(t: &Tree, keys: &[u64], g: usize, out: &mut Vec<bool>) {
    out.clear();
    out.resize(keys.len(), false);
    if keys.is_empty() || t.root == NIL {
        return;
    }
    let g = g.max(1).min(keys.len());
    // (query index, node to examine); node == NIL marks a free lane.
    let mut lanes: Vec<(usize, u32)> = vec![(0, NIL); g];
    let mut next_query = 0usize;
    let mut live = 0usize;
    for lane in lanes.iter_mut() {
        *lane = (next_query, t.root);
        next_query += 1;
        live += 1;
    }
    while live > 0 {
        for lane in lanes.iter_mut() {
            let (q, node) = *lane;
            if node == NIL {
                continue;
            }
            let n = &t.nodes[node as usize];
            let key = keys[q];
            let next = if key == n.key {
                out[q] = true;
                NIL
            } else if key < n.key {
                n.left
            } else {
                n.right
            };
            if next != NIL {
                prefetch(&t.nodes[next as usize]);
                lane.1 = next;
            } else if next_query < keys.len() {
                // This lookup is done (found or fell off the tree): start the next query in the same lane.
                *lane = (next_query, t.root);
                prefetch(&t.nodes[t.root as usize]);
                next_query += 1;
            } else {
                lane.1 = NIL;
                live -= 1;
            }
        }
    }
}
