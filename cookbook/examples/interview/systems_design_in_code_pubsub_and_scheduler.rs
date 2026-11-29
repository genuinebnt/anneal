//! RECIPE 5273 (interview): "design it, then code the core": pub/sub on one log where slow subscribers do not stall fast ones, and a job scheduler with delays, priorities and retries.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_pubsub_and_scheduler
//! COMMON USES: Kafka-style logs, job queues.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 5 of 8 of the design questions. Before: systems_design_in_code_typeahead_and_crawler.rs (Q7-Q8). Next: systems_design_in_code_leases_and_ids.rs (Q11-Q12).
//!
//! TRY NEXT:
//!   - [M] In Q9 add a "block the publisher" retention policy next to "trim and report a gap"; show with a stalled subscriber what each one costs.
//!
//! QUESTION BANK
//! Q9. Design pub/sub where slow subscribers do not stall fast ones. [Medium] [asked: common]
//! Q10. Design a job scheduler with delays, priorities and retries. [Medium] [asked: very common]

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// ---------------------------------------------------------------------------
// Q9. pub/sub
// ---------------------------------------------------------------------------
/// REQUIREMENTS: every subscriber sees a topic's messages in order, at its own pace; memory is bounded.
/// NUMBERS: 100k msg/s x 500 B = 50 MB/s; one shared log, not one copy per subscriber: 1000 subscribers would be 50 GB/s of copies.
/// API: publish(msg) -> offset; poll(sub, max) -> Ok(batch) or Gap; seek(sub, offset). DATA: append-only log + one cursor per subscriber.
/// CORE: retention trims the head. A subscriber whose cursor is behind the head gets an explicit GAP, never silent loss.
/// FAILURES: slow subscriber (alert on lag); subscriber crash before committing its cursor (redelivery).
/// TRADE-OFFS: trim (publisher never blocks, laggards lose) versus backpressure (nobody loses, one laggard stalls all).
/// REALLY TESTING: log + cursor versus per-subscriber queues. WRONG: removing a message once ONE subscriber read it.
/// FOLLOW-UP: partitions and consumer groups: ordering holds only within a partition.
struct Topic {
    log: VecDeque<u64>,
    head: u64,
    retain: usize,
}
impl Topic {
    fn publish(&mut self, v: u64) {
        self.log.push_back(v);
        if self.log.len() > self.retain {
            self.log.pop_front();
            self.head += 1;
        }
    }
    /// Err(n) = n messages were trimmed before this subscriber read them; the cursor jumps to the head.
    fn poll(&self, cursor: &mut u64, max: usize) -> Result<Vec<u64>, u64> {
        if *cursor < self.head {
            let lost = self.head - *cursor;
            *cursor = self.head;
            return Err(lost);
        }
        let out: Vec<u64> = self
            .log
            .iter()
            .skip((*cursor - self.head) as usize)
            .take(max)
            .copied()
            .collect();
        *cursor += out.len() as u64;
        Ok(out)
    }
}
fn q9_pubsub() {
    let mut r = Rng(9);
    let mut t = Topic {
        log: VecDeque::new(),
        head: 0,
        retain: 64,
    };
    let speeds = [20usize, 6, 1];
    let (mut cursors, mut got, mut lost, mut next_expected) =
        ([0u64; 3], [0u64; 3], [0u64; 3], [0u64; 3]);
    let total = 20_000u64;
    let mut published = 0;
    while published < total || cursors.iter().any(|&c| c < total) {
        if published < total {
            for _ in 0..r.below(9) {
                if published < total {
                    t.publish(published);
                    published += 1;
                }
            }
        }
        for s in 0..3 {
            match t.poll(&mut cursors[s], speeds[s]) {
                Ok(batch) => {
                    for v in batch {
                        assert_eq!(v, next_expected[s], "in order and contiguous between gaps");
                        next_expected[s] += 1;
                        got[s] += 1;
                    }
                }
                Err(n) => {
                    lost[s] += n;
                    next_expected[s] += n;
                }
            }
        }
        assert!(t.log.len() <= 64);
    }
    assert!(
        (0..3).all(|s| got[s] + lost[s] == total),
        "every message is either delivered or reported lost"
    );
    assert!(lost[0] == 0 && lost[2] > lost[1]);
    println!("   delivered {got:?} / reported lost {lost:?} for fast, medium and slow subscribers");
}

// ---------------------------------------------------------------------------
// Q10. job scheduler
// ---------------------------------------------------------------------------
/// REQUIREMENTS: run jobs at or after run_at, higher priority first among due jobs, FIFO inside a priority, bounded retries.
/// NUMBERS: 10 M jobs/day ~ 115/s; 1 M pending delayed jobs x 200 B = 200 MB: an in-memory index over a durable table is enough.
/// API: submit(job, run_at, priority); poll(now) -> job?; fail(job, now). DATA: jobs table; index (state, run_at) and (priority, seq).
/// CORE: TWO heaps: `delayed` by time and `ready` by (priority, sequence). Promote everything due, then pop the best ready job.
///   One heap keyed (run_at, priority) is wrong: an old low-priority job would beat a newer high-priority one.
/// FAILURES: worker dies (lease + heartbeat); duplicate firing (idempotent jobs); starvation of low priority (aging or quotas).
/// TRADE-OFFS: strict priority is simple and can starve.
/// REALLY TESTING: choosing the two orderings. WRONG: polling the whole table every tick.
/// NOT CODED: `fail` and the retry limit. The check resubmits a failed job itself, so it says nothing about bounded retries.
/// FOLLOW-UP: cron schedules and missed runs after downtime: run once, run all, or skip?
type ReadyKey = (u8, Reverse<u64>, u64); // (priority, older first, job)
#[derive(Default)]
struct Scheduler {
    delayed: BinaryHeap<Reverse<(u64, u64, u8, u64)>>, // (run_at, seq, priority, job)
    ready: BinaryHeap<ReadyKey>,
    seq: u64,
}
impl Scheduler {
    fn submit(&mut self, job: u64, run_at: u64, priority: u8) {
        self.seq += 1;
        self.delayed
            .push(Reverse((run_at, self.seq, priority, job)));
    }
    fn poll(&mut self, now: u64) -> Option<u64> {
        while self.delayed.peek().is_some_and(|d| d.0.0 <= now) {
            let Reverse((_, seq, priority, job)) = self.delayed.pop().unwrap();
            self.ready.push((priority, Reverse(seq), job));
        }
        self.ready.pop().map(|x| x.2)
    }
}
fn q10_scheduler() {
    let mut r = Rng(10);
    for _ in 0..200 {
        let mut s = Scheduler::default();
        let mut model: Vec<(u64, u64, u8, u64)> = vec![]; // (run_at, seq, priority, job), searched linearly
        let (mut now, mut next_job, mut seq) = (0, 0u64, 0);
        let mut attempts = HashMap::<u64, u32>::new();
        let mut prio_of = HashMap::new();
        for _ in 0..300 {
            now += r.below(3);
            if r.below(2) == 0 {
                let (run_at, p) = (now + r.below(20), r.below(3) as u8);
                s.submit(next_job, run_at, p);
                seq += 1;
                model.push((run_at, seq, p, next_job));
                prio_of.insert(next_job, p);
                next_job += 1;
                continue;
            }
            let best = (0..model.len())
                .filter(|&i| model[i].0 <= now)
                .max_by_key(|&i| (model[i].2, Reverse(model[i].1)));
            let want = best.map(|i| model.remove(i).3);
            assert_eq!(s.poll(now), want);
            if let Some(job) = want {
                let n = attempts.entry(job).or_default();
                *n += 1;
                if r.below(3) == 0 && *n < 3 {
                    let run_at = now + (1 << *n);
                    s.submit(job, run_at, prio_of[&job]);
                    seq += 1;
                    model.push((run_at, seq, prio_of[&job], job));
                }
            }
        }
    }
    println!(
        "   200 random runs with resubmitted failures: two-heap scheduler matched a linear-scan model"
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q9 pub/sub", q9_pubsub),
        ("Q10 job scheduler", q10_scheduler),
    ];
    for (name, run) in questions {
        println!("{name}");
        run();
    }
    println!("all 2 design cores verified");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_subscriber_gets_a_gap_report_then_catches_up() {
        let mut t = Topic {
            log: VecDeque::new(),
            head: 0,
            retain: 2,
        };
        (1..=3).for_each(|v| t.publish(v));
        let mut cursor = 0;
        assert_eq!(t.poll(&mut cursor, 10), Err(1), "message 1 was trimmed");
        assert_eq!(t.poll(&mut cursor, 10), Ok(vec![2, 3]));
        assert_eq!(t.poll(&mut cursor, 10), Ok(vec![]));
    }

    #[test]
    fn due_jobs_come_out_by_priority_then_age() {
        let mut s = Scheduler::default();
        s.submit(1, 10, 9); // high priority, but not due yet
        s.submit(2, 0, 1);
        s.submit(3, 0, 5);
        s.submit(4, 0, 5);
        let order: Vec<_> = std::iter::from_fn(|| s.poll(0)).collect();
        assert_eq!(order, [3, 4, 2]);
        assert_eq!(s.poll(10), Some(1));
    }
}
