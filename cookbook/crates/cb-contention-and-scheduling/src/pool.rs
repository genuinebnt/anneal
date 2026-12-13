//! A shared-queue pool against a work-stealing pool, on the same tasks.
//!
//! The **shared** pool has one queue behind one lock. Every worker takes the lock to get every task, so the lock's cache line
//! and the lock itself are the limit: a task shorter than the cost of that hand-off cannot be parallelized.
//!
//! The **stealing** pool gives each worker its own deque behind its own lock. A worker takes from the back of its own deque
//! (the task it most recently touched) and, when empty, steals from the *front* of another's, so owner and thief seldom want
//! the same end. Locks are rarely contended, and the lock a worker takes most is almost always in its own cache.
//!
//! Both run a fixed batch, so the oracle is exact: each task runs once, and the sum of the results equals a sequential run.
//! The deques are `Mutex<VecDeque>`, not a lock-free Chase-Lev deque; that keeps the code short and shows the design, and the
//! lesson says what the lock-free version would change.
//!
//! A task is `units` rounds of a mixing function. [`ns_per_unit`] calibrates that to wall time on the machine at hand.

use std::collections::VecDeque;
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// The work of one task: `units` rounds of a dependent mixing function. Returns a value that depends on every round.
#[inline(never)]
pub fn burn(units: u64, seed: u64) -> u64 {
    let mut x = seed | 1;
    for _ in 0..units {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    black_box(x)
}

/// Nanoseconds per unit of `burn`, measured on one thread.
pub fn ns_per_unit() -> f64 {
    let t0 = Instant::now();
    black_box(burn(20_000_000, 1));
    t0.elapsed().as_nanos() as f64 / 20_000_000.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sizes {
    /// Every task the same.
    Uniform,
    /// One task in 50 is 50 times larger than the rest. The total work is unchanged.
    HeavyTail,
}

/// The `units` of each of `n` tasks, with the given total work spread over them.
pub fn make_tasks(n: usize, total_units: u64, sizes: Sizes) -> Vec<u64> {
    match sizes {
        Sizes::Uniform => vec![total_units / n as u64; n],
        Sizes::HeavyTail => {
            // weights: 1 for 49 tasks in 50, 50 for the others
            let weight_sum: u64 = (0..n).map(|i| if i % 50 == 0 { 50 } else { 1 }).sum();
            (0..n).map(|i| total_units * if i % 50 == 0 { 50 } else { 1 } / weight_sum).collect()
        }
    }
}

/// The result every correct pool must produce.
pub fn sequential(tasks: &[u64]) -> u64 {
    tasks.iter().enumerate().fold(0u64, |acc, (i, &u)| acc.wrapping_add(burn(u, i as u64)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Tasks dealt round-robin to the workers' own deques.
    Balanced,
    /// All tasks begin in worker 0's deque.
    Skewed,
}

pub struct Outcome {
    pub wall_ns: f64,
    pub result: u64,
    /// Tasks run by a worker other than the one they started with (stealing pool only).
    pub stolen: u64,
}

pub fn run_shared(workers: usize, tasks: &[u64]) -> Outcome {
    let queue: Mutex<VecDeque<(usize, u64)>> = Mutex::new(tasks.iter().copied().enumerate().collect());
    let sum = AtomicU64::new(0);
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut local = 0u64;
                while let Some((i, u)) = { let mut q = queue.lock().unwrap(); q.pop_front() } {
                    local = local.wrapping_add(burn(u, i as u64));
                }
                sum.fetch_add(local, Ordering::Relaxed);
            });
        }
    });
    Outcome { wall_ns: t0.elapsed().as_nanos() as f64, result: sum.load(Ordering::Relaxed), stolen: 0 }
}

pub fn run_stealing(workers: usize, tasks: &[u64], start: Start) -> Outcome {
    let deques: Vec<Mutex<VecDeque<(usize, u64)>>> = (0..workers).map(|_| Mutex::new(VecDeque::new())).collect();
    for (i, &u) in tasks.iter().enumerate() {
        let w = if start == Start::Balanced { i % workers } else { 0 };
        deques[w].lock().unwrap().push_back((i, u));
    }
    let sum = AtomicU64::new(0);
    let stolen = AtomicU64::new(0);
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for me in 0..workers {
            let (deques, sum, stolen) = (&deques, &sum, &stolen);
            s.spawn(move || {
                let (mut local, mut my_stolen) = (0u64, 0u64);
                loop {
                    // Own deque first, from the back.
                    let own = deques[me].lock().unwrap().pop_back();
                    let job = match own {
                        Some(j) => Some((j, false)),
                        None => {
                            // Then steal from the front of the others, starting at the next worker so thieves spread out.
                            (1..workers).find_map(|k| deques[(me + k) % workers].lock().unwrap().pop_front()).map(|j| (j, true))
                        }
                    };
                    let Some(((i, u), was_stolen)) = job else { break };
                    my_stolen += was_stolen as u64;
                    local = local.wrapping_add(burn(u, i as u64));
                }
                sum.fetch_add(local, Ordering::Relaxed);
                stolen.fetch_add(my_stolen, Ordering::Relaxed);
            });
        }
    });
    Outcome { wall_ns: t0.elapsed().as_nanos() as f64, result: sum.load(Ordering::Relaxed), stolen: stolen.load(Ordering::Relaxed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(sizes: Sizes) -> Vec<u64> {
        make_tasks(5_000, 5_000_000, sizes)
    }

    #[test]
    fn heavy_tail_keeps_the_total_work() {
        let (a, b) = (make_tasks(10_000, 1_000_000, Sizes::Uniform), make_tasks(10_000, 1_000_000, Sizes::HeavyTail));
        let (sa, sb): (u64, u64) = (a.iter().sum(), b.iter().sum());
        assert!(sa.abs_diff(sb) < 10_000, "{sa} vs {sb}");
        assert!(b.iter().max().unwrap() > &(b.iter().min().unwrap() * 40));
    }

    #[test]
    fn both_pools_produce_the_sequential_result() {
        for sizes in [Sizes::Uniform, Sizes::HeavyTail] {
            let tasks = small(sizes);
            let want = sequential(&tasks);
            for workers in [1, 2, 4] {
                assert_eq!(run_shared(workers, &tasks).result, want, "shared x{workers} {sizes:?}");
                for start in [Start::Balanced, Start::Skewed] {
                    assert_eq!(run_stealing(workers, &tasks, start).result, want, "stealing x{workers} {sizes:?} {start:?}");
                }
            }
        }
    }

    #[test]
    fn a_skewed_start_makes_the_other_workers_steal() {
        let tasks = small(Sizes::Uniform);
        let o = run_stealing(4, &tasks, Start::Skewed);
        assert!(o.stolen > 0);
        assert!(o.stolen <= tasks.len() as u64);
    }

    #[test]
    fn a_balanced_start_of_equal_tasks_steals_little() {
        let tasks = small(Sizes::Uniform);
        let o = run_stealing(4, &tasks, Start::Balanced);
        assert!(o.stolen < tasks.len() as u64 / 2, "stole {}", o.stolen);
    }

    #[test]
    fn an_empty_batch_finishes() {
        assert_eq!(run_shared(3, &[]).result, 0);
        assert_eq!(run_stealing(3, &[], Start::Balanced).result, 0);
    }
}
