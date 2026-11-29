//! Queues and the testers that drive them, on a virtual clock in microseconds. A FCFS queue with c servers,
//! Poisson arrivals, the area under "number in system" (Little's law), Erlang C and the M/M/c mean; then a service
//! with a planted stall, a closed-loop and an open-loop tester, N users with think time, and a knee finder.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::Rng;
use crate::instruments::Sketch;

/// One job through a queue: when it arrived, started service and left, in microseconds.
#[derive(Clone, Copy)]
pub struct Job {
    pub arrival: u64, // microseconds
    pub start: u64,
    pub end: u64,
}

/// FCFS with `c` identical servers. `service(i, start)` returns the service time of job i.
pub fn serve_fcfs(
    arrivals: &[u64],
    c: usize,
    mut service: impl FnMut(usize, u64) -> u64,
) -> Vec<Job> {
    let mut free: BinaryHeap<Reverse<u64>> = (0..c).map(|_| Reverse(0)).collect();
    arrivals
        .iter()
        .enumerate()
        .map(|(i, &arrival)| {
            let Reverse(available) = free.pop().unwrap();
            let start = arrival.max(available);
            let end = start + service(i, start);
            free.push(Reverse(end));
            Job {
                arrival,
                start,
                end,
            }
        })
        .collect()
}
pub(crate) fn poisson_arrivals(n: usize, per_second: f64, r: &mut Rng) -> Vec<u64> {
    let mut t = 0.0;
    (0..n)
        .map(|_| {
            t += r.exponential(1e6 / per_second);
            t as u64
        })
        .collect()
}

/// Integral of "number in system" over [from, to], computed from the arrive/leave events alone.
pub(crate) fn area_in_system(jobs: &[Job], from: u64, to: u64) -> u64 {
    let mut events: Vec<(u64, i64)> = jobs
        .iter()
        .flat_map(|j| [(j.arrival, 1), (j.end, -1)])
        .collect();
    events.sort_unstable();
    let (mut n, mut last, mut area) = (0i64, from, 0u64);
    for (t, d) in events {
        let clipped = t.clamp(from, to);
        area += n as u64 * (clipped - last);
        (n, last) = (n + d, clipped);
    }
    area + n as u64 * (to - last)
}
pub fn erlang_c(c: u32, offered: f64) -> f64 {
    // Erlang B by its stable recurrence, then convert
    let b = (1..=c).fold(1.0, |b, k| offered * b / (f64::from(k) + offered * b));
    let rho = offered / f64::from(c);
    b / (1.0 - rho + rho * b)
}

/// Mean time in system, seconds.
pub fn mmc_mean_sojourn(c: u32, lambda: f64, mu: f64) -> f64 {
    assert!(lambda < f64::from(c) * mu, "unstable: no steady state");
    erlang_c(c, lambda / mu) / (f64::from(c) * mu - lambda) + 1.0 / mu
}

// ---- coordinated omission

pub(crate) const INTERVAL: u64 = 10_000; // intended: one request every 10 ms
pub(crate) const STALL_FROM: u64 = 20_000_000;
pub(crate) const STALL_TO: u64 = 22_000_000; // the planted fault: nothing completes for 2 s
const REQUESTS: u64 = 10_000; // 100 s of intended load
fn stalling_service(start: u64, normal: u64) -> u64 {
    if (STALL_FROM..STALL_TO).contains(&start) {
        STALL_TO - start + normal
    } else {
        normal
    }
}

/// One user, paced at INTERVAL, that waits for each reply. Returns latency measured from the ACTUAL send.
pub(crate) fn closed_loop(service: u64) -> Vec<u64> {
    let (mut now, mut out) = (0u64, vec![]);
    for i in 0..REQUESTS {
        now = now.max(i * INTERVAL);
        let end = now + stalling_service(now, service);
        out.push(end - now);
        now = end;
    }
    out
}

/// Requests leave on schedule whatever happens; latency is measured from the INTENDED time.
pub(crate) fn open_loop(service: u64) -> Vec<u64> {
    let arrivals: Vec<u64> = (0..REQUESTS).map(|i| i * INTERVAL).collect();
    serve_fcfs(&arrivals, 1, |_, start| stalling_service(start, service))
        .iter()
        .map(|j| j.end - j.arrival)
        .collect()
}
pub(crate) fn sketch_of(values: &[u64], correction: Option<u64>) -> Sketch {
    let mut s = Sketch::new(0.01);
    for &v in values {
        match correction {
            Some(interval) => s.record_corrected(v as f64, interval as f64),
            None => s.record(v as f64),
        }
    }
    s
}

// ---- open vs closed loop under load, and finding the knee

/// N users with exponential think time against one server; returns (throughput per s, mean latency s).
pub(crate) fn closed_users(
    users: usize,
    think: f64,
    service: f64,
    completions: usize,
) -> (f64, f64) {
    let mut r = Rng(users as u64);
    let mut sending: BinaryHeap<Reverse<u64>> = (0..users)
        .map(|_| Reverse(r.exponential(think) as u64))
        .collect();
    let (mut free_at, mut total, mut last) = (0u64, 0u64, 0u64);
    for _ in 0..completions {
        let Reverse(arrival) = sending.pop().unwrap(); // FCFS: the earliest sender is served first
        let end = arrival.max(free_at) + r.exponential(service) as u64;
        (free_at, last) = (end, end);
        total += end - arrival;
        sending.push(Reverse(end + r.exponential(think) as u64));
    }
    (
        completions as f64 / last as f64 * 1e6,
        total as f64 / completions as f64 / 1e6,
    )
}

/// Kneedle-style: after scaling both axes to [0, 1], the point furthest BELOW the chord from first to last point.
pub(crate) fn knee(points: &[(f64, f64)]) -> usize {
    let (x0, y0) = points[0];
    let (x1, y1) = points[points.len() - 1];
    let gap = |&(x, y): &(f64, f64)| (x - x0) / (x1 - x0) - (y - y0) / (y1 - y0);
    (0..points.len())
        .max_by(|&a, &b| gap(&points[a]).total_cmp(&gap(&points[b])))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_servers_take_two_jobs_at_once() {
        let jobs = serve_fcfs(&[0, 0, 0], 2, |_, _| 10);
        let starts: Vec<u64> = jobs.iter().map(|j| j.start).collect();
        assert_eq!(starts, [0, 0, 10]);
    }

    #[test]
    fn the_area_in_system_is_the_sum_of_sojourns() {
        let jobs = serve_fcfs(&[0, 5], 1, |_, _| 10);
        assert_eq!(area_in_system(&jobs, 0, 20), 10 + 15);
    }

    #[test]
    fn the_closed_loop_tester_sees_the_stall_once() {
        let slow = closed_loop(100)
            .into_iter()
            .filter(|&l| l > 100_000)
            .count();
        assert_eq!(slow, 1);
    }

    #[test]
    fn the_knee_of_a_hockey_stick_is_its_bend() {
        let pts = [(0.0, 0.0), (1.0, 0.1), (2.0, 0.2), (3.0, 0.3), (4.0, 3.0)];
        assert_eq!(knee(&pts), 3);
    }
}
