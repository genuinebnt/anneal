//! A deterministic model of morsel scheduling on a machine with several nodes.
//!
//! The data is a list of morsels, each living on one node. A worker sits on a node. A morsel costs `base` time units when
//! its data is on the worker's node and `base * remote` when it is not, and each node's memory serves at most `bw` workers
//! at full speed (each morsel also gets a fixed jitter of 0 to 40 percent): more concurrent readers of one node slow each new morsel down in proportion. This is a model, not a measurement.

#[derive(Clone, Copy, Debug)]
pub struct Machine {
    pub nodes: usize,
    pub workers_per_node: usize,
    /// Cost multiplier for reading another node's memory.
    pub remote: f64,
    /// Concurrent readers one node's memory serves without slowing down.
    pub bw: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// A loader thread on node 0 touched every page first, so all data lives on node 0.
    FirstTouchOneNode,
    /// Morsel i lives on node i % nodes.
    Interleaved,
    /// The first n/nodes morsels live on node 0, the next on node 1, and so on.
    Partitioned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Each free worker takes the next unprocessed morsel in order.
    Naive,
    /// Each free worker takes the next morsel on its own node, and only when there is none steals one from the node with the most left.
    LocalFirst,
}

#[derive(Debug)]
pub struct Outcome {
    pub makespan: f64,
    pub remote_fraction: f64,
    pub processed: Vec<u32>, // how many times each morsel ran
}

pub fn place(n: usize, nodes: usize, p: Placement) -> Vec<usize> {
    (0..n)
        .map(|i| match p {
            Placement::FirstTouchOneNode => 0,
            Placement::Interleaved => i % nodes,
            Placement::Partitioned => (i * nodes / n).min(nodes - 1),
        })
        .collect()
}

pub fn run(m: Machine, home: &[usize], policy: Policy) -> Outcome {
    let n = home.len();
    let workers = m.nodes * m.workers_per_node;
    let node_of = |w: usize| w / m.workers_per_node;
    // per-node queues of unprocessed morsels in order, and one global order for Naive
    let mut queue: Vec<std::collections::VecDeque<usize>> = vec![Default::default(); m.nodes];
    for (i, &h) in home.iter().enumerate() {
        queue[h].push_back(i);
    }
    let mut taken = vec![false; n];
    let mut next_global = 0usize;
    let mut free_at = vec![0.0f64; workers];
    let mut busy_on_node: Vec<Vec<f64>> = vec![vec![]; m.nodes]; // end times of running morsels, by data node
    let mut processed = vec![0u32; n];
    let (mut remote, mut done) = (0usize, 0usize);
    while done < n {
        // the worker that frees first picks next (ties: lowest id)
        let w = (0..workers).min_by(|&a, &b| free_at[a].partial_cmp(&free_at[b]).unwrap().then(a.cmp(&b))).unwrap();
        let now = free_at[w];
        let wn = node_of(w);
        let morsel = match policy {
            Policy::Naive => {
                while taken[next_global] {
                    next_global += 1;
                }
                next_global
            }
            Policy::LocalFirst => {
                let from = if !queue[wn].is_empty() { wn } else { (0..m.nodes).max_by_key(|&k| queue[k].len()).unwrap() };
                *queue[from].front().unwrap()
            }
        };
        taken[morsel] = true;
        let h = home[morsel];
        if let Some(p) = queue[h].iter().position(|&x| x == morsel) {
            queue[h].remove(p);
        }
        busy_on_node[h].retain(|&e| e > now);
        let concurrent = busy_on_node[h].len() as f64 + 1.0;
        let slow = (concurrent / m.bw).max(1.0);
        let is_remote = h != wn;
        // a fixed jitter of 0 to 40 percent per morsel stops identical workers from marching in lock step, which
        // would make any in-order policy look perfectly local by accident
        let jitter = 1.0 + (morsel as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17) as f64 / u64::MAX as f64 * 0.4;
        let cost = jitter * if is_remote { m.remote } else { 1.0 } * slow;
        let end = now + cost;
        busy_on_node[h].push(end);
        free_at[w] = end;
        processed[morsel] += 1;
        done += 1;
        remote += is_remote as usize;
    }
    Outcome { makespan: free_at.iter().cloned().fold(0.0, f64::max), remote_fraction: remote as f64 / n as f64, processed }
}
