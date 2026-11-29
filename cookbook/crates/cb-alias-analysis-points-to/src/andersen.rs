//! Andersen's analysis: inclusion constraints solved on a graph with a worklist. Difference propagation pushes only
//! what is new since a node's last visit; cycle elimination collapses copy-edge cycles (Tarjan SCC) into one
//! union-find representative, before solving and each time the worklist drains.

use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::constraints::{Con, Cons};
use crate::ir::pairs_of;

#[derive(Default, Clone, Copy)]
pub(crate) struct AStats {
    pub(crate) moved: u64,
    pub(crate) merged: u32,
    pops: u64,
    nodes: usize,
}
struct Andersen {
    parent: Vec<u32>,
    pts: Vec<BTreeSet<u32>>,
    delta: Vec<BTreeSet<u32>>,
    succ: Vec<BTreeSet<u32>>,
    loads: Vec<Vec<(u32, usize)>>,
    stores: Vec<Vec<(usize, u32)>>,
    fields: HashMap<(u32, usize), u32>,
    work: VecDeque<u32>,
    queued: Vec<bool>,
    diff: bool,
    st: AStats,
}

impl Andersen {
    fn new(diff: bool) -> Self {
        Andersen {
            parent: vec![],
            pts: vec![],
            delta: vec![],
            succ: vec![],
            loads: vec![],
            stores: vec![],
            fields: HashMap::new(),
            work: VecDeque::new(),
            queued: vec![],
            diff,
            st: AStats::default(),
        }
    }
    fn new_node(&mut self) -> u32 {
        let id = self.parent.len() as u32;
        self.parent.push(id);
        self.pts.push(BTreeSet::new());
        self.delta.push(BTreeSet::new());
        self.succ.push(BTreeSet::new());
        self.loads.push(vec![]);
        self.stores.push(vec![]);
        self.queued.push(false);
        id
    }
    fn find(&mut self, mut n: u32) -> u32 {
        let mut r = n;
        while self.parent[r as usize] != r {
            r = self.parent[r as usize];
        }
        while self.parent[n as usize] != r {
            let nx = self.parent[n as usize];
            self.parent[n as usize] = r;
            n = nx;
        }
        r
    }
    fn enqueue(&mut self, n: u32) {
        if !self.queued[n as usize] {
            self.queued[n as usize] = true;
            self.work.push_back(n);
        }
    }
    fn add_pts(&mut self, n: u32, o: u32) {
        let n = self.find(n);
        if self.pts[n as usize].insert(o) {
            self.delta[n as usize].insert(o);
            self.enqueue(n);
        }
    }
    /// pts(b) >= pts(a). A NEW edge must carry everything `a` already knows (the delta only covers future news).
    fn add_edge(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b && self.succ[a as usize].insert(b) {
            let all: Vec<u32> = self.pts[a as usize].iter().copied().collect();
            for o in all {
                self.st.moved += 1;
                self.add_pts(b, o);
            }
        }
    }
    fn field_node(&mut self, o: u32, f: usize) -> u32 {
        if let Some(&n) = self.fields.get(&(o, f)) {
            return n;
        }
        let n = self.new_node();
        self.fields.insert((o, f), n);
        n
    }
    fn run(&mut self, cycle: bool) {
        if cycle {
            self.collapse();
        }
        loop {
            while let Some(n) = self.work.pop_front() {
                self.queued[n as usize] = false;
                if self.find(n) != n {
                    continue; // merged away; its rep was enqueued with the full set
                }
                self.st.pops += 1;
                let d: Vec<u32> = if self.diff {
                    std::mem::take(&mut self.delta[n as usize])
                        .into_iter()
                        .collect()
                } else {
                    self.delta[n as usize].clear();
                    self.pts[n as usize].iter().copied().collect()
                };
                if d.is_empty() {
                    continue;
                }
                for (x, f) in self.loads[n as usize].clone() {
                    for &o in &d {
                        let fnode = self.field_node(o, f);
                        self.add_edge(fnode, x);
                    }
                }
                for (f, y) in self.stores[n as usize].clone() {
                    for &o in &d {
                        let fnode = self.field_node(o, f);
                        self.add_edge(y, fnode);
                    }
                }
                for s in self.succ[n as usize].clone() {
                    let s = self.find(s);
                    if s == n {
                        continue;
                    }
                    self.st.moved += d.len() as u64;
                    for &o in &d {
                        self.add_pts(s, o);
                    }
                }
            }
            if !(cycle && self.collapse()) {
                break;
            }
        }
    }
    /// Tarjan SCC over the copy graph of representatives; every non-trivial SCC becomes one node.
    fn collapse(&mut self) -> bool {
        let n = self.parent.len();
        let mut adj: Vec<Vec<usize>> = vec![vec![]; n];
        for (a, out) in adj.iter_mut().enumerate() {
            if self.parent[a] as usize != a {
                continue;
            }
            let ss: Vec<u32> = self.succ[a].iter().copied().collect();
            for s in ss {
                let s = self.find(s) as usize;
                if s != a {
                    out.push(s);
                }
            }
        }
        let (mut index, mut low) = (vec![usize::MAX; n], vec![0usize; n]);
        let (mut on, mut stack, mut sccs, mut idx) =
            (vec![false; n], vec![], Vec::<Vec<usize>>::new(), 0usize);
        for root in 0..n {
            if self.parent[root] as usize != root || index[root] != usize::MAX {
                continue;
            }
            index[root] = idx;
            low[root] = idx;
            idx += 1;
            stack.push(root);
            on[root] = true;
            let mut call = vec![(root, 0usize)];
            while let Some(&(v, i)) = call.last() {
                if i < adj[v].len() {
                    call.last_mut().unwrap().1 += 1;
                    let w = adj[v][i];
                    if index[w] == usize::MAX {
                        index[w] = idx;
                        low[w] = idx;
                        idx += 1;
                        stack.push(w);
                        on[w] = true;
                        call.push((w, 0));
                    } else if on[w] {
                        low[v] = low[v].min(index[w]);
                    }
                } else {
                    call.pop();
                    if let Some(&(p, _)) = call.last() {
                        low[p] = low[p].min(low[v]);
                    }
                    if low[v] == index[v] {
                        let mut comp = vec![];
                        loop {
                            let w = stack.pop().unwrap();
                            on[w] = false;
                            comp.push(w);
                            if w == v {
                                break;
                            }
                        }
                        if comp.len() > 1 {
                            sccs.push(comp);
                        }
                    }
                }
            }
        }
        let any = !sccs.is_empty();
        for comp in sccs {
            let r = comp[0];
            for &m in &comp[1..] {
                self.parent[m] = r as u32;
                self.st.merged += 1;
                let (p, s) = (
                    std::mem::take(&mut self.pts[m]),
                    std::mem::take(&mut self.succ[m]),
                );
                let (l, t) = (
                    std::mem::take(&mut self.loads[m]),
                    std::mem::take(&mut self.stores[m]),
                );
                self.pts[r].extend(p);
                self.succ[r].extend(s);
                self.loads[r].extend(l);
                self.stores[r].extend(t);
            }
            for &m in &comp {
                self.succ[r].remove(&(m as u32));
            }
            self.delta[r] = self.pts[r].clone(); // new members must be re-run against all loads/stores
            self.enqueue(r as u32);
        }
        any
    }
}

pub(crate) struct AndRes {
    pub(crate) pts: Vec<BTreeSet<u32>>, // per main variable
    pub(crate) pairs: BTreeSet<(usize, usize)>,
    pub(crate) fieldpts: HashMap<(u32, usize), BTreeSet<u32>>,
    pub(crate) st: AStats,
}

pub(crate) fn run_andersen(c: &Cons, nmain: usize, diff: bool, cycle: bool) -> AndRes {
    let mut a = Andersen::new(diff);
    for _ in 0..c.nvars {
        a.new_node();
    }
    for con in &c.cons {
        match *con {
            Con::Addr(x, o) => a.add_pts(x, o),
            Con::Copy(x, y) => a.add_edge(y, x),
            Con::Load(x, y, f) => a.loads[y as usize].push((x, f)),
            Con::Store(x, f, y) => a.stores[x as usize].push((f, y)),
        }
    }
    a.run(cycle);
    let pts: Vec<BTreeSet<u32>> = (0..nmain)
        .map(|v| {
            let n = a.find(c.vars[&(0, 0, v)]);
            a.pts[n as usize].clone()
        })
        .collect();
    let fkeys: Vec<((u32, usize), u32)> = a.fields.iter().map(|(k, v)| (*k, *v)).collect();
    let mut fieldpts = HashMap::new();
    for (k, n) in fkeys {
        let r = a.find(n);
        fieldpts.insert(k, a.pts[r as usize].clone());
    }
    a.st.nodes = a.parent.len();
    let pairs = pairs_of(nmain, |x, y| pts[x].intersection(&pts[y]).next().is_some());
    AndRes {
        pts,
        pairs,
        fieldpts,
        st: a.st,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constraints::gen_cons;
    use crate::ir::{B, Prog, parse};

    fn cons(src: &str, nvars: usize) -> Cons {
        let mut b = B::default();
        let body = parse(src, &mut b);
        gen_cons(
            &Prog {
                nvars,
                funcs: vec![],
                body,
            },
            0,
            true,
        )
    }

    #[test]
    fn a_copy_cycle_collapses_into_one_node() {
        let c = cons("x0 = new\nx1 = x0\nx2 = x1\nx0 = x2", 3);
        let r = run_andersen(&c, 3, true, true);
        assert_eq!(r.st.merged, 2);
        assert!(r.pts.iter().all(|s| s.len() == 1));
    }

    #[test]
    fn the_optimisations_change_the_cost_but_not_the_answer() {
        let src =
            "x0 = new\nx1 = new\nx0.0 = x1\nx2 = x0.0\nx3 = x2\nx2 = x3\nx3.1 = x0\nx4 = x1.1";
        let c = cons(src, 5);
        let fast = run_andersen(&c, 5, true, true);
        let naive = run_andersen(&c, 5, false, false);
        assert_eq!(fast.pts, naive.pts);
        assert_eq!(fast.pairs, naive.pairs);
        assert_eq!(naive.st.merged, 0);
    }

    #[test]
    fn a_load_reads_what_a_store_wrote_through_an_alias() {
        let c = cons("x0 = new\nx1 = x0\nx2 = new\nx1.0 = x2\nx3 = x0.0", 4);
        let r = run_andersen(&c, 4, true, true);
        assert!(r.pairs.contains(&(2, 3)));
        assert!(!r.pairs.contains(&(0, 2)));
    }
}
