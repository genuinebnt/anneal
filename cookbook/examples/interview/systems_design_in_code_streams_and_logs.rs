//! RECIPE 5275 (interview): "design it, then code the core": top K trending items over an unbounded stream, and a log aggregation pipeline with backpressure.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_streams_and_logs
//! COMMON USES: trending lists, log shippers.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 7 of 8 of the design questions. Before: systems_design_in_code_leases_and_ids.rs (Q11-Q12). Next: systems_design_in_code_flags_and_search.rs (Q15-Q16).
//!
//! QUESTION BANK
//! Q13. Design "top K trending items" over an unbounded stream. [Hard] [asked: common]
//! Q14. Design a log aggregation pipeline with backpressure. [Medium] [asked: common]

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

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
// Q13. top-K heavy hitters
// ---------------------------------------------------------------------------
/// REQUIREMENTS: the ~K most frequent items in a huge stream, bounded memory, approximate is acceptable.
/// NUMBERS: 1e9 events/day over 1e8 distinct items: exact counts ~ 1e8 x 50 B = 5 GB; a 4 x 65536 sketch of u64 = 2 MB.
/// API: add(item); top(k). DATA: Count-Min sketch (d rows x w counters) + a set of at most K candidates ordered by estimate.
/// CORE: add increments one counter per row; the estimate is the MINIMUM. It never undercounts, and overcounts by at most eN/w
///   with probability >= 1 - e^-d. Keep the K items with the highest estimates in an ordered set.
/// FAILURES: sliding windows need a sketch per time bucket (sketches add cell by cell); hash flooding (seed the hashes).
/// TRADE-OFFS: rare items are badly overestimated; only the heavy ones are trustworthy.
/// REALLY TESTING: do you know the direction and size of the error? WRONG: a size-K heap of exact counts that forgets evicted items.
/// FOLLOW-UP: Space-Saving / Misra-Gries give deterministic guarantees with a different structure.
struct TopK {
    rows: Vec<Vec<u64>>,
    best: BTreeSet<(u64, u64)>, // (estimate, item)
    estimate_of: HashMap<u64, u64>,
    k: usize,
}
impl TopK {
    fn new(depth: usize, width: usize, k: usize) -> Self {
        TopK {
            rows: vec![vec![0; width]; depth],
            best: BTreeSet::new(),
            estimate_of: HashMap::new(),
            k,
        }
    }
    fn cell(&self, row: usize, item: u64) -> usize {
        (mix(item ^ mix(row as u64 + 1)) % self.rows[row].len() as u64) as usize
    }
    fn estimate(&self, item: u64) -> u64 {
        (0..self.rows.len())
            .map(|d| self.rows[d][self.cell(d, item)])
            .min()
            .unwrap()
    }
    fn add(&mut self, item: u64) {
        for d in 0..self.rows.len() {
            let c = self.cell(d, item);
            self.rows[d][c] += 1;
        }
        let est = self.estimate(item);
        if let Some(old) = self.estimate_of.insert(item, est) {
            self.best.remove(&(old, item));
        }
        self.best.insert((est, item));
        if self.best.len() > self.k {
            let (_, evicted) = self.best.pop_first().unwrap();
            self.estimate_of.remove(&evicted);
        }
    }
}
fn q13_topk() {
    let mut r = Rng(13);
    // Zipf-like stream: item i has weight 1/(i+1)
    let cumulative: Vec<f64> = (0..20_000)
        .scan(0.0, |s, i| {
            *s += 1.0 / f64::from(i + 1);
            Some(*s)
        })
        .collect();
    let (mut sketch, mut exact) = (TopK::new(4, 2048, 20), HashMap::<u64, u64>::new());
    let n = 200_000u64;
    for _ in 0..n {
        let x = (r.next() as f64 / u64::MAX as f64) * cumulative[cumulative.len() - 1];
        let item = cumulative.partition_point(|&c| c < x) as u64;
        sketch.add(item);
        *exact.entry(item).or_default() += 1;
    }
    let bound = (std::f64::consts::E * n as f64 / 2048.0) as u64;
    let mut over = 0;
    for (&item, &c) in &exact {
        let est = sketch.estimate(item);
        assert!(est >= c, "Count-Min never undercounts");
        over += usize::from(est - c > bound);
    }
    assert!(
        (over as f64) < exact.len() as f64 * 0.02,
        "theory: at most e^-4 = 1.8% of items beyond the bound, got {over}"
    );
    let mut truth: Vec<(Reverse<u64>, u64)> =
        exact.iter().map(|(&i, &c)| (Reverse(c), i)).collect();
    truth.sort_unstable();
    let hits = truth
        .iter()
        .take(10)
        .filter(|(_, i)| sketch.estimate_of.contains_key(i))
        .count();
    assert_eq!(
        hits, 10,
        "all true top-10 items are among the 20 candidates"
    );
    assert!(sketch.estimate_of.len() == 20 && sketch.best.len() == 20);
    println!(
        "   200000 events, {} distinct: top-10 recall 10/10, {over} items beyond the eN/w bound of {bound}",
        exact.len()
    );
}

// ---------------------------------------------------------------------------
// Q14. log aggregation
// ---------------------------------------------------------------------------
/// REQUIREMENTS: ship logs from many hosts to storage; a storage outage must not exhaust host memory or stall the application.
/// NUMBERS: 5000 hosts x 200 lines/s x 300 B = 300 MB/s ~ 26 TB/day raw; ~10x compression; buffer 1 minute of an outage per host = 3.6 MB.
/// API: agent.log(line) (never blocks); sink.write(batch_id, lines). DATA: bounded buffer; batches (host, sequence); partitions by (service, hour).
/// CORE: bounded queue with a counted drop policy; batch by size or age; retry the SAME batch with the SAME id so the sink can dedupe.
/// FAILURES: sink down (buffer then drop, and report drops IN the log stream); lost ack (dedupe by batch id); agent crash (tail files from a saved offset).
/// TRADE-OFFS: block (no loss, app latency tied to logging) versus drop (app safe, gaps).
/// REALLY TESTING: backpressure as an explicit decision. WRONG: unbounded channel.
/// FOLLOW-UP: severity-aware dropping; the index cost versus grep over compressed chunks.
#[derive(Default)]
struct Agent {
    buffer: VecDeque<u64>,
    in_flight: Option<(u64, Vec<u64>)>,
    next_batch: u64,
    dropped: u64,
    oldest_since: u64,
}
impl Agent {
    const CAP: usize = 200;
    const BATCH: usize = 50;
    const MAX_AGE: u64 = 10;
    fn log(&mut self, line: u64, now: u64) {
        if self.buffer.len() == Self::CAP {
            self.dropped += 1; // drop the NEWEST: what is buffered usually explains how the trouble started
            return;
        }
        if self.buffer.is_empty() {
            self.oldest_since = now;
        }
        self.buffer.push_back(line);
    }
    fn flush(&mut self, now: u64, sink: &mut dyn FnMut(u64, &[u64]) -> bool) {
        let due = self.buffer.len() >= Self::BATCH
            || (!self.buffer.is_empty() && now >= self.oldest_since + Self::MAX_AGE);
        if self.in_flight.is_none() && due {
            let take = self.buffer.len().min(Self::BATCH);
            self.next_batch += 1;
            self.in_flight = Some((self.next_batch, self.buffer.drain(..take).collect()));
            self.oldest_since = now;
        }
        if let Some((id, lines)) = &self.in_flight
            && sink(*id, lines)
        {
            self.in_flight = None;
        }
    }
}
fn q14_logs() {
    let mut r = Rng(14);
    let mut agent = Agent::default();
    let (mut stored, mut seen_batches, mut redundant) = (Vec::new(), HashSet::new(), 0);
    let mut produced = 0u64;
    for now in 0..6000u64 {
        let producing = now < 5000;
        if producing {
            for _ in 0..r.below(12) {
                agent.log(produced, now);
                produced += 1;
            }
        }
        let outage = (1000..1400).contains(&now);
        agent.flush(now, &mut |id, lines| {
            if outage || r.below(10) == 0 {
                return false;
            }
            if seen_batches.insert(id) {
                stored.extend_from_slice(lines);
            } else {
                redundant += 1;
            }
            r.below(8) != 0 // sometimes the write succeeds but the ack is lost
        });
        let buffered = agent.buffer.len()
            + agent.in_flight.as_ref().map_or(0, |(id, l)| {
                if seen_batches.contains(id) {
                    0
                } else {
                    l.len()
                }
            });
        assert_eq!(
            produced,
            stored.len() as u64 + agent.dropped + buffered as u64,
            "every line is stored, dropped (and counted) or still held"
        );
        assert!(agent.buffer.len() <= Agent::CAP);
    }
    assert!(agent.buffer.is_empty() && agent.in_flight.is_none());
    assert!(
        stored.windows(2).all(|w| w[0] < w[1]),
        "order kept, no duplicates"
    );
    assert!(agent.dropped > 0 && redundant > 0);
    println!(
        "   {produced} lines: {} stored, {} dropped during the outage and counted, {redundant} retried batches deduplicated",
        stored.len(),
        agent.dropped
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q13 top-K heavy hitters", q13_topk),
        ("Q14 log aggregation", q14_logs),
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
    fn the_sketch_never_underestimates_and_keeps_the_k_heaviest() {
        let mut t = TopK::new(4, 1024, 2);
        for (item, times) in [(1, 5), (2, 3), (3, 1)] {
            (0..times).for_each(|_| t.add(item));
        }
        assert!(t.estimate(1) >= 5 && t.estimate(2) >= 3);
        let kept: Vec<u64> = t.best.iter().map(|&(_, item)| item).collect();
        assert_eq!(kept, [2, 1]);
    }

    #[test]
    fn a_full_buffer_drops_new_lines_and_a_failed_batch_is_retried_with_its_id() {
        let mut a = Agent::default();
        (0..Agent::CAP as u64 + 1).for_each(|l| a.log(l, 0));
        assert_eq!((a.buffer.len(), a.dropped), (Agent::CAP, 1));
        let mut calls = Vec::new();
        a.flush(0, &mut |id, lines| {
            calls.push((id, lines.len()));
            false // the store is down
        });
        a.flush(1, &mut |id, lines| {
            calls.push((id, lines.len()));
            true
        });
        assert_eq!(
            calls,
            [(1, Agent::BATCH), (1, Agent::BATCH)],
            "same id, so the store can dedupe"
        );
    }
}
