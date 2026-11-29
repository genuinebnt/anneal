//! RECIPE 5363 (algorithms): scheduling against deadlines: job sequencing as a matroid (union-find slots), earliest deadline first, and the task scheduler with cooldown.
//! LEVEL: intermediate
//! Use in: schedulers, job queues, real-time systems, interview "greedy" tags.   Run: cargo run --release --example greedy_and_interval_algorithms_deadlines
//! COMMON USES: batch and CPU job scheduling, earliest-deadline-first in real-time kernels, rate-limited task queues with a cooldown per kind.
#![allow(dead_code)]
//!
//! WHAT: section 10 schedules unit-time jobs with a profit and a deadline. The feasible sets form a MATROID, so "sort by profit, keep the job
//! if the set is still feasible" is optimal. The feasibility test is union-find: each job takes the LATEST free slot at or before its
//! deadline, and find(t) returns that slot (0 means none). Section 11 minimises the maximum lateness with earliest deadline first (EDF): two
//! adjacent jobs out of deadline order can swap without making things worse, so sorting by deadline is optimal. Shortest job first, the
//! tempting rule, loses. Then the task scheduler with cooldown: a closed formula, checked against a BFS over every schedule.
//! Every algorithm is checked against a brute-force or DP optimum on hundreds to thousands of seeded random instances. For
//! each classic trap, the plausible-but-wrong greedy runs on the same instances, so the program FINDS a counterexample (and
//! asserts that the correct greedy never loses). Seeing the failure is the point: "greedy works here" is a theorem, not a feeling.
//! The two proof templates: STAYS AHEAD (after each step greedy's partial solution is at least as good as any other) and
//! EXCHANGE (swap an optimal solution's first differing choice for greedy's without making it worse). The lead file of the
//! set, greedy_and_interval_algorithms.rs, explains both.
//!
//! THE SET: the greedy and interval sections are split by topic, one file each. Sections keep their numbers, so "section 3"
//! means that section, in whichever file holds it:
//!   greedy_and_interval_algorithms                       1 interval scheduling, 4 stabbing (minimum arrows)
//!   greedy_and_interval_algorithms_rooms_and_calendars   2 meeting rooms, 5 My Calendar I, II and III
//!   greedy_and_interval_algorithms_merge_and_sweep       3 merge, insert, intersect, 6 skyline and rectangle union
//!   greedy_and_interval_algorithms_exchange_arguments    7 Huffman, 8 fractional vs 0/1 knapsack, 9 coin systems
//!   greedy_and_interval_algorithms_deadlines             10 job sequencing (a matroid), 11 EDF and the task scheduler
//!   greedy_and_interval_algorithms_array_greedies        12 gas station, jumps, candy, cookies, queue, 13 monotonic stack
//!   greedy_and_interval_algorithms_graphs_and_set_cover  14 Kruskal, Prim and Dijkstra, 15 greedy set cover
//!
//! See also: examples/interview/heaps_streams_scheduling_questions.rs (Q18 task scheduler) and examples/os_and_storage/scheduler_policies.rs.
//! Read: Kleinberg and Tardos, Algorithm Design, chapter 4 (greedy): https://www.cs.princeton.edu/~wayne/kleinberg-tardos/pearson/04GreedyAlgorithms-2x2.pdf
//! Jeff Erickson, Algorithms, chapter 4 (greedy): https://jeffe.cs.illinois.edu/teaching/algorithms/book/04-greedy.pdf   https://en.wikipedia.org/wiki/Matroid
//!
//! TRY NEXT:
//!   - [S] In `job_sequencing`, give each job the EARLIEST free slot instead of the latest. Find a counterexample with the subset brute force.
//!   - [M] Make `task_scheduler` return the schedule itself (task letters and idles), and check that its length equals the formula and the cooldown holds.
//!   - [M] Give the jobs of section 11 weights and minimise the weighted maximum lateness. Does EDF still win? Let the permutation brute force decide.

use std::cmp::Reverse;
use std::collections::HashSet;

// =====================================================================================================================
// Plumbing.
// =====================================================================================================================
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
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

struct Dsu {
    p: Vec<usize>,
}
impl Dsu {
    fn new(n: usize) -> Self {
        Dsu {
            p: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.p[x] != x {
            let root = self.find(self.p[x]);
            self.p[x] = root; // path compression
        }
        self.p[x]
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        self.p[a] = b;
        true
    }
}

// =====================================================================================================================
// 10. Job sequencing with deadlines (unit-time jobs, profit, deadline d: must finish by slot d). Feasible sets form a MATROID, so "sort by profit, keep if still feasible" is optimal.
//     Feasibility test via union-find: assign each job the LATEST free slot <= its deadline; find(t) returns that slot (0 = none).
// =====================================================================================================================
fn job_sequencing(jobs: &[(usize, u32)]) -> u32 {
    let max_d = jobs.iter().map(|j| j.0).max().unwrap_or(0);
    let mut slot = Dsu::new(max_d + 1); // slot[t] points to the nearest free slot at or before t
    let mut order: Vec<(usize, u32)> = jobs.to_vec();
    order.sort_by_key(|j| Reverse(j.1));
    let mut total = 0;
    for (d, p) in order {
        let free = slot.find(d);
        if free > 0 {
            slot.p[free] = free - 1; // occupy: future lookups skip to the previous slot
            total += p;
        }
    }
    total
}
fn job_sequencing_brute(jobs: &[(usize, u32)]) -> u32 {
    let n = jobs.len();
    (0u32..1 << n)
        .filter_map(|m| {
            let mut ds: Vec<usize> = (0..n)
                .filter(|&i| m >> i & 1 == 1)
                .map(|i| jobs[i].0)
                .collect();
            ds.sort();
            ds.iter()
                .enumerate()
                .all(|(i, &d)| d > i)
                .then(|| (0..n).filter(|&i| m >> i & 1 == 1).map(|i| jobs[i].1).sum())
        })
        .max()
        .unwrap()
}
fn section10_jobs() {
    let mut r = Rng(0x10B5);
    for _ in 0..800 {
        let n = 1 + r.below(10) as usize;
        let jobs: Vec<(usize, u32)> = (0..n)
            .map(|_| (r.range(1, 6) as usize, r.range(1, 50) as u32))
            .collect();
        assert_eq!(
            job_sequencing(&jobs),
            job_sequencing_brute(&jobs),
            "{jobs:?}"
        );
    }
    println!(
        "10. job sequencing: DSU slot assignment equals the subset brute force on 800 instances"
    );
}

// =====================================================================================================================
// 11. Minimise maximum lateness (EDF) and the task scheduler with cooldown.
//     EDF EXCHANGE PROOF: if two adjacent jobs are out of deadline order (inversion), swapping them does not increase the maximum lateness; sorting by deadline removes all inversions.
// =====================================================================================================================
fn max_lateness(jobs: &[(i64, i64)]) -> i64 {
    // Back to back from time 0 in the given order; lateness = finish - due (may be negative, which means early).
    let mut t = 0;
    jobs.iter()
        .map(|&(len, due)| {
            t += len;
            t - due
        })
        .max()
        .unwrap_or(0)
}
fn edf(jobs: &[(i64, i64)]) -> i64 {
    let mut v = jobs.to_vec();
    v.sort_by_key(|j| j.1);
    max_lateness(&v)
}
fn shortest_job_first(jobs: &[(i64, i64)]) -> i64 {
    let mut v = jobs.to_vec();
    v.sort_by_key(|j| j.0);
    max_lateness(&v)
}
fn permutations(n: usize) -> Vec<Vec<usize>> {
    fn rec(cur: &mut Vec<usize>, used: &mut Vec<bool>, out: &mut Vec<Vec<usize>>) {
        if cur.len() == used.len() {
            out.push(cur.clone());
            return;
        }
        for i in 0..used.len() {
            if !used[i] {
                used[i] = true;
                cur.push(i);
                rec(cur, used, out);
                cur.pop();
                used[i] = false;
            }
        }
    }
    let mut out = Vec::new();
    rec(&mut Vec::new(), &mut vec![false; n], &mut out);
    out
}
/// Task scheduler with cooldown n between equal tasks: closed form (max_freq - 1) * (n + 1) + (tasks with max_freq), but never less than the task count.
fn task_scheduler(counts: &[u32], n: u32) -> u32 {
    let total: u32 = counts.iter().sum();
    let maxf = counts.iter().copied().max().unwrap_or(0);
    let ties = counts.iter().filter(|&&c| c == maxf).count() as u32;
    total.max(maxf.saturating_sub(1) * (n + 1) + ties)
}
/// Oracle: BFS over (remaining counts, cooldown left per type); idle is allowed.
fn task_scheduler_bfs(counts: &[u32], n: u32) -> u32 {
    type State = (Vec<u32>, Vec<u32>);
    let k = counts.len();
    let mut layer: HashSet<State> = HashSet::from([(counts.to_vec(), vec![0; k])]);
    let mut steps = 0;
    loop {
        if layer.iter().any(|(rem, _)| rem.iter().all(|&c| c == 0)) {
            return steps;
        }
        let mut next = HashSet::new();
        for (rem, cd) in &layer {
            let tick =
                |cd: &Vec<u32>| -> Vec<u32> { cd.iter().map(|&c| c.saturating_sub(1)).collect() };
            next.insert((rem.clone(), tick(cd))); // idle
            for i in 0..k {
                if rem[i] > 0 && cd[i] == 0 {
                    let (mut rem2, mut cd2) = (rem.clone(), tick(cd));
                    rem2[i] -= 1;
                    cd2[i] = n;
                    next.insert((rem2, cd2));
                }
            }
        }
        layer = next;
        steps += 1;
    }
}
fn section11_lateness_cooldown() {
    let mut r = Rng(0xED0);
    let mut sjf_loses = 0;
    for _ in 0..600 {
        let n = 1 + r.below(6) as usize;
        let jobs: Vec<(i64, i64)> = (0..n).map(|_| (r.range(1, 8), r.range(1, 20))).collect();
        let best = permutations(n)
            .iter()
            .map(|p| max_lateness(&p.iter().map(|&i| jobs[i]).collect::<Vec<_>>()))
            .min()
            .unwrap();
        assert_eq!(edf(&jobs), best, "{jobs:?}");
        assert!(shortest_job_first(&jobs) >= best);
        sjf_loses += (shortest_job_first(&jobs) > best) as u32;
    }
    assert!(
        sjf_loses > 0,
        "shortest-job-first is the wrong greedy for lateness"
    );
    for _ in 0..300 {
        let k = 1 + r.below(4) as usize;
        let counts: Vec<u32> = (0..k).map(|_| r.range(1, 3) as u32).collect();
        let n = r.below(4) as u32;
        assert_eq!(
            task_scheduler(&counts, n),
            task_scheduler_bfs(&counts, n),
            "{counts:?} n={n}"
        );
    }
    assert_eq!(task_scheduler(&[3, 3], 2), 8, "A B _ A B _ A B");
    println!(
        "11. EDF equals the best of all permutations on 600 instances (SJF lost {sjf_loses}x); cooldown formula equals BFS on 300"
    );
}

fn main() {
    section10_jobs();
    section11_lateness_cooldown();
    println!("all deadline and cooldown sections verified");
}
