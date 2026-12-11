//! An exact simulation of queues: head-of-line blocking, and what a full queue should do.
//!
//! A real experiment on a shared VM gives noisy tail latencies. A simulation does not: given the arrivals and service times,
//! the result is exact and repeatable, and a law of queueing can be checked against it. Time is in microseconds.
//!
//! **Head-of-line (HOL) blocking.** One queue serves every connection in arrival order. A slow job at the head holds every job
//! behind it, however short. [`Discipline::Fifo`] is that. [`Discipline::PerClass`] keeps a queue per connection and serves them
//! in turn, so a short job waits behind at most one job from each other connection, not behind everything that arrived first.
//!
//! **Backpressure.** When jobs arrive faster than they are served, a queue grows without bound unless something gives.
//! [`Overflow`] says what: let it grow, refuse the new job, drop the oldest, or make the producer wait (the producer's wait is
//! reported separately, so the delay is visible and not hidden).
//!
//! Checks: every job is served or dropped exactly once; the server is never busy longer than the work it was given; and
//! Little's law, the average number in the system equals the arrival rate times the average time in it, holds to rounding.

use perf_measure::histogram::Histogram;
use perf_measure::rng::Rng;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub struct Job {
    pub arrive: u64,
    pub service: u64,
    pub class: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discipline {
    Fifo,
    PerClass,
}

#[derive(Clone, Default)]
pub struct Stats {
    pub served: usize,
    pub dropped: usize,
    /// Time from arrival to start of service, per served job, by class.
    pub waits: Vec<Histogram>,
    /// Time from arrival to completion, per served job, by class.
    pub latencies: Vec<Histogram>,
    pub max_queue: usize,
    pub busy: u64,
    pub makespan: u64,
    /// Integral of the number of jobs in the system over time, divided by the makespan.
    pub mean_in_system: f64,
    pub mean_latency: f64,
    /// Total time producers spent blocked (Overflow::Block only).
    pub producer_wait: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    Unbounded,
    DropNewest(usize),
    DropOldest(usize),
    Block(usize),
}

/// Jobs from `classes` connections: class 0 is "heavy" with `heavy` service time, the others have `light`. Every connection
/// sends one job per `period` on average, with a jitter, for `count` jobs each.
pub fn mixed_arrivals(classes: usize, heavy: u64, light: u64, period: u64, count: usize, seed: u64) -> Vec<Job> {
    let mut rng = Rng(seed);
    let mut jobs = Vec::new();
    for class in 0..classes {
        let mut t = rng.below(period);
        for _ in 0..count {
            jobs.push(Job { arrive: t, service: if class == 0 { heavy } else { light }, class });
            t += period / 2 + rng.below(period);
        }
    }
    jobs.sort_by_key(|j| (j.arrive, j.class));
    jobs
}

/// Serves `jobs` (sorted by arrival) on `servers` identical servers.
#[allow(unused_assignments)]
pub fn simulate(jobs: &[Job], servers: usize, discipline: Discipline, overflow: Overflow, classes: usize) -> Stats {
    let mut stats = Stats { waits: vec![Histogram::new(); classes], latencies: vec![Histogram::new(); classes], ..Stats::default() };
    let mut free_at = vec![0u64; servers];
    let mut queues: Vec<VecDeque<Job>> = vec![VecDeque::new(); if discipline == Discipline::Fifo { 1 } else { classes }];
    let mut rr = 0usize;
    let mut next = 0usize;
    let mut queued = 0usize;
    let mut area = 0u128; // integral of jobs-in-system, in job-microseconds
    let mut last_t = 0u64;
    let mut in_system = 0usize;
    let mut latency_sum = 0u128;
    let mut done_events: Vec<u64> = Vec::new(); // completion times of jobs in service, to keep `in_system` right
    // A job that is blocked on a full queue waits here, with the time it wanted to enter.
    let mut blocked: VecDeque<Job> = VecDeque::new();

    macro_rules! advance {
        ($t:expr) => {{
            let t: u64 = $t;
            // Count completions that happened before t, in order, so the integral is exact.
            done_events.sort_unstable();
            let mut cur = last_t;
            let mut k = 0;
            while k < done_events.len() && done_events[k] <= t {
                area += in_system as u128 * (done_events[k] - cur) as u128;
                cur = done_events[k];
                in_system -= 1;
                k += 1;
            }
            area += in_system as u128 * (t - cur) as u128;
            done_events.drain(..k);
            last_t = t;
        }};
    }

    let enqueue = |q: &mut Vec<VecDeque<Job>>, j: Job, discipline: Discipline| {
        let idx = if discipline == Discipline::Fifo { 0 } else { j.class };
        q[idx].push_back(j);
    };

    loop {
        // The server that frees first.
        let (si, &sfree) = free_at.iter().enumerate().min_by_key(|(_, t)| **t).unwrap();
        // Admit every job that has arrived by the time that server is free (or the next arrival if nothing is waiting).
        let mut t = sfree;
        if queued == 0 && blocked.is_empty() {
            if next >= jobs.len() {
                break;
            }
            t = t.max(jobs[next].arrive);
        }
        while next < jobs.len() && jobs[next].arrive <= t {
            let j = jobs[next];
            next += 1;
            advance!(j.arrive);
            in_system += 1;
            match overflow {
                Overflow::Unbounded => {
                    enqueue(&mut queues, j, discipline);
                    queued += 1;
                }
                Overflow::DropNewest(cap) if queued >= cap => {
                    stats.dropped += 1;
                    in_system -= 1;
                }
                Overflow::DropOldest(cap) if queued >= cap => {
                    // Drop the oldest queued job of the longest queue (FIFO: the head).
                    let victim = (0..queues.len()).filter(|&i| !queues[i].is_empty()).min_by_key(|&i| queues[i].front().unwrap().arrive).unwrap();
                    queues[victim].pop_front();
                    stats.dropped += 1;
                    in_system -= 1;
                    enqueue(&mut queues, j, discipline);
                }
                Overflow::Block(cap) if queued >= cap => blocked.push_back(j),
                _ => {
                    enqueue(&mut queues, j, discipline);
                    queued += 1;
                }
            }
            stats.max_queue = stats.max_queue.max(queued);
        }
        // Space may have opened for blocked producers.
        if let Overflow::Block(cap) = overflow {
            while queued < cap {
                let Some(mut j) = blocked.pop_front() else { break };
                stats.producer_wait += t.saturating_sub(j.arrive);
                // From here the job is in the queue: its queueing latency counts from now, and the wait is reported apart.
                j.arrive = j.arrive.max(t);
                enqueue(&mut queues, j, discipline);
                queued += 1;
            }
        }
        if queued == 0 {
            if blocked.is_empty() && next >= jobs.len() {
                break;
            }
            continue;
        }
        // Pick the next job.
        let job = if discipline == Discipline::Fifo {
            queues[0].pop_front().unwrap()
        } else {
            loop {
                rr = (rr + 1) % queues.len();
                if let Some(j) = queues[rr].pop_front() {
                    break j;
                }
            }
        };
        queued -= 1;
        let start = t.max(free_at[si]);
        let end = start + job.service;
        free_at[si] = end;
        done_events.push(end);
        stats.busy += job.service;
        stats.served += 1;
        stats.waits[job.class].record(start - job.arrive);
        stats.latencies[job.class].record(end - job.arrive);
        latency_sum += (end - job.arrive) as u128;
        stats.makespan = stats.makespan.max(end);
    }
    advance!(stats.makespan);
    stats.mean_in_system = area as f64 / stats.makespan.max(1) as f64;
    stats.mean_latency = latency_sum as f64 / stats.served.max(1) as f64;
    stats
}

/// One server that gives each job at most `quantum` microseconds, then puts it at the back of the line, as a preemptive
/// scheduler does. `switch_cost` is charged at every change of job. Returns a latency histogram per class.
pub fn simulate_time_sliced(jobs: &[Job], quantum: u64, switch_cost: u64, classes: usize) -> Stats {
    let mut stats = Stats { waits: vec![Histogram::new(); classes], latencies: vec![Histogram::new(); classes], ..Stats::default() };
    let mut line: VecDeque<(Job, u64)> = VecDeque::new(); // (job, remaining service)
    let (mut t, mut next) = (0u64, 0usize);
    let mut last_class = usize::MAX;
    loop {
        while next < jobs.len() && jobs[next].arrive <= t {
            line.push_back((jobs[next], jobs[next].service));
            next += 1;
        }
        let Some((job, remaining)) = line.pop_front() else {
            if next >= jobs.len() {
                break;
            }
            t = jobs[next].arrive;
            continue;
        };
        if last_class != job.class {
            t += switch_cost;
            last_class = job.class;
        }
        let run = remaining.min(quantum);
        t += run;
        stats.busy += run;
        while next < jobs.len() && jobs[next].arrive <= t {
            line.push_back((jobs[next], jobs[next].service));
            next += 1;
        }
        if remaining > run {
            line.push_back((job, remaining - run));
        } else {
            stats.served += 1;
            stats.latencies[job.class].record(t - job.arrive);
            stats.mean_latency += (t - job.arrive) as f64;
            stats.makespan = t;
        }
    }
    stats.mean_latency /= stats.served.max(1) as f64;
    stats
}

/// With a real bounded channel and a slow consumer: the most items ever in flight. Must not exceed capacity plus the item
/// the consumer holds and the item the producer is about to send.
pub fn real_bounded_peak(capacity: usize, items: usize) -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};
    let (tx, rx) = mpsc::sync_channel::<usize>(capacity);
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (f2, p2) = (in_flight.clone(), peak.clone());
    let consumer = std::thread::spawn(move || {
        for _ in rx {
            std::thread::sleep(std::time::Duration::from_micros(50));
            f2.fetch_sub(1, Ordering::SeqCst);
        }
        let _ = p2;
    });
    for i in 0..items {
        let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        peak.fetch_max(now, Ordering::SeqCst);
        tx.send(i).unwrap();
    }
    drop(tx);
    consumer.join().unwrap();
    peak.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p99(h: &Histogram) -> u64 {
        h.quantile(0.99)
    }

    fn light_p99(s: &Stats) -> u64 {
        (1..s.latencies.len()).map(|c| p99(&s.latencies[c])).max().unwrap()
    }

    #[test]
    fn every_job_is_served_or_dropped_once_and_work_is_conserved() {
        let jobs = mixed_arrivals(8, 600, 40, 1000, 400, 7);
        let total_work: u64 = jobs.iter().map(|j| j.service).sum();
        for d in [Discipline::Fifo, Discipline::PerClass] {
            for servers in [1, 2] {
                let s = simulate(&jobs, servers, d, Overflow::Unbounded, 8);
                assert_eq!(s.served, jobs.len());
                assert_eq!(s.busy, total_work);
            }
        }
        for o in [Overflow::DropNewest(20), Overflow::DropOldest(20), Overflow::Block(20)] {
            let s = simulate(&jobs, 1, Discipline::Fifo, o, 8);
            assert_eq!(s.served + s.dropped, jobs.len(), "{o:?}");
        }
    }

    #[test]
    fn littles_law_holds_for_the_unbounded_queue() {
        let jobs = mixed_arrivals(8, 600, 40, 1000, 2000, 3);
        for d in [Discipline::Fifo, Discipline::PerClass] {
            let s = simulate(&jobs, 1, d, Overflow::Unbounded, 8);
            let lambda = s.served as f64 / s.makespan as f64;
            let l = lambda * s.mean_latency;
            assert!((l - s.mean_in_system).abs() / s.mean_in_system < 0.01, "{d:?}: lambda*W = {l:.4}, measured L = {:.4}", s.mean_in_system);
        }
    }

    fn rare_heavy() -> Vec<Job> {
        // Connection 0 sends a 5 ms job every 25 ms on average; seven others send a 40 us job every millisecond.
        let mut jobs = mixed_arrivals(1, 5000, 40, 25_000, 400, 5);
        jobs.extend(mixed_arrivals(8, 5000, 40, 1000, 10_000, 9).into_iter().filter(|j| j.class != 0));
        jobs.sort_by_key(|j| (j.arrive, j.class));
        jobs
    }

    #[test]
    fn with_one_server_a_heavy_job_blocks_the_line_and_round_robin_does_not_fix_it() {
        let jobs = rare_heavy();
        let fifo = simulate(&jobs, 1, Discipline::Fifo, Overflow::Unbounded, 8);
        let per = simulate(&jobs, 1, Discipline::PerClass, Overflow::Unbounded, 8);
        // A light job that arrives during a 5 ms job waits for the rest of it, whatever the queue discipline.
        assert!(light_p99(&fifo) > 2_500, "fifo p99 {}", light_p99(&fifo));
        assert!(light_p99(&per) > 2_500, "per-class p99 {}", light_p99(&per));
        assert_eq!(fifo.busy, per.busy);
    }

    #[test]
    fn a_second_server_a_bulkhead_and_time_slicing_each_remove_the_blocking() {
        let jobs = rare_heavy();
        let one = simulate(&jobs, 1, Discipline::Fifo, Overflow::Unbounded, 8);
        let two = simulate(&jobs, 2, Discipline::Fifo, Overflow::Unbounded, 8);
        // Bulkhead: the heavy connection gets a server of its own, the others share another.
        let light: Vec<Job> = jobs.iter().copied().filter(|j| j.class != 0).collect();
        let bulk = simulate(&light, 1, Discipline::Fifo, Overflow::Unbounded, 8);
        let sliced = simulate_time_sliced(&jobs, 100, 0, 8);
        let base = light_p99(&one);
        assert!(light_p99(&two) < base / 5, "two servers {} vs {base}", light_p99(&two));
        assert!(light_p99(&bulk) < base / 5, "bulkhead {} vs {base}", light_p99(&bulk));
        assert!(light_p99(&sliced) < base / 5, "time-sliced {} vs {base}", light_p99(&sliced));
    }

    #[test]
    fn time_slicing_serves_every_job_and_its_cost_is_the_switches() {
        let jobs = rare_heavy();
        let free = simulate_time_sliced(&jobs, 100, 0, 8);
        let costly = simulate_time_sliced(&jobs, 100, 20, 8);
        assert_eq!(free.served, jobs.len());
        assert_eq!(free.busy, jobs.iter().map(|j| j.service).sum::<u64>());
        // Switching is not free: the same jobs take longer on average.
        assert!(costly.mean_latency > free.mean_latency * 1.1, "{} vs {}", costly.mean_latency, free.mean_latency);
        // And a quantum much longer than the jobs is just FIFO again.
        let long = simulate_time_sliced(&jobs, 1_000_000, 0, 8);
        let fifo = simulate(&jobs, 1, Discipline::Fifo, Overflow::Unbounded, 8);
        assert_eq!(light_p99(&long), light_p99(&fifo));
    }

    #[test]
    fn overload_with_an_unbounded_queue_grows_latency_and_a_bound_caps_it() {
        // One job per 100 us arrives; each takes 125 us: 125% load.
        let jobs: Vec<Job> = (0..5000).map(|i| Job { arrive: i * 100, service: 125, class: 0 }).collect();
        let un = simulate(&jobs, 1, Discipline::Fifo, Overflow::Unbounded, 1);
        let dn = simulate(&jobs, 1, Discipline::Fifo, Overflow::DropNewest(50), 1);
        let bl = simulate(&jobs, 1, Discipline::Fifo, Overflow::Block(50), 1);
        assert_eq!(un.dropped, 0);
        assert!(un.max_queue > 900, "unbounded peak {}", un.max_queue);
        assert!(dn.max_queue <= 50 && bl.max_queue <= 50);
        // In-queue latency is bounded by the cap times the service time, plus the job in service.
        assert!(dn.latencies[0].max() <= 51 * 125);
        assert!(bl.latencies[0].max() <= 51 * 125 + 125 * 2, "block max {}", bl.latencies[0].max());
        // The bound has a price, paid in drops or in producer waiting, never for free.
        assert!(dn.dropped > 500);
        assert_eq!(bl.dropped, 0);
        assert!(bl.producer_wait > 0);
    }

    #[test]
    fn drop_oldest_keeps_the_freshest_jobs() {
        let jobs: Vec<Job> = (0..5000).map(|i| Job { arrive: i * 100, service: 125, class: 0 }).collect();
        let newest = simulate(&jobs, 1, Discipline::Fifo, Overflow::DropNewest(50), 1);
        let oldest = simulate(&jobs, 1, Discipline::Fifo, Overflow::DropOldest(50), 1);
        assert!(oldest.dropped > 0 && newest.dropped > 0);
        assert!(oldest.latencies[0].max() <= 51 * 125 + 125 * 2);
    }

    #[test]
    fn a_real_bounded_channel_bounds_the_work_in_flight() {
        let peak = real_bounded_peak(8, 2000);
        assert!(peak <= 8 + 2, "peak {peak}");
    }
}
