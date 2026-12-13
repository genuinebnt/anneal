//! RECIPE 5271 (interview): "design it, then code the core": a message queue with at-least-once delivery, and a notification system with retries and deduplication.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_queues_and_notifications
//! COMMON USES: SQS-style queues, notification pipelines.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 3 of 8 of the design questions. Before: systems_design_in_code_cache_and_wal.rs (Q3-Q4). Next: systems_design_in_code_typeahead_and_crawler.rs (Q7-Q8).
//!
//! TRY NEXT:
//!   - [A] PROJECT: join Q5 (queue), Q6 (dedupe) and Q10 (delayed jobs, in systems_design_in_code_pubsub_and_scheduler.rs) into one notification service, crash it between any two steps and keep the effect exactly once.
//!
//! QUESTION BANK
//! Q5. Design a message queue with at-least-once delivery. [Medium] [asked: very common]
//! Q6. Design a notification system with retries and deduplication. [Medium] [asked: very common]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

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
// Q5. message queue with at-least-once delivery
// ---------------------------------------------------------------------------
/// REQUIREMENTS: publish, receive, ack; a consumer that dies must not lose its message; poison messages must not loop for ever.
/// NUMBERS: 10k msg/s x 1 KB = 10 MB/s; 4-day retention ~ 3.5 TB before replication.
/// API: send(body); receive(now) -> (id, receipt); ack(receipt). DATA: messages(id, body, visible_at, deliveries, receipt).
/// CORE: receive HIDES a message until now + visibility timeout and issues a fresh receipt; only the latest receipt can ack.
///   After MAX deliveries the message moves to the dead-letter queue.
/// FAILURES: slow consumer (redelivered while still working: consumers MUST be idempotent, or extend the timeout with a heartbeat).
/// TRADE-OFFS: long timeout = slow recovery; short timeout = duplicates. "Exactly once" is at-least-once + idempotent effect.
/// REALLY TESTING: where duplicates come from. WRONG: delete on receive.
/// FOLLOW-UP: FIFO per key (message groups: one in flight per group). The linear scan here must become two ordered indexes.
#[derive(Default)]
struct Queue {
    msgs: BTreeMap<u64, (u64, u32, u64)>, // id -> (visible_at, deliveries, current receipt)
    dead: Vec<u64>,
    next_id: u64,
    next_receipt: u64,
}
impl Queue {
    const VISIBILITY: u64 = 10;
    const MAX_DELIVERIES: u32 = 5;
    fn send(&mut self) -> u64 {
        self.next_id += 1;
        self.msgs.insert(self.next_id, (0, 0, 0));
        self.next_id
    }
    fn receive(&mut self, now: u64) -> Option<(u64, u64)> {
        loop {
            let id = *self.msgs.iter().find(|(_, m)| m.0 <= now)?.0;
            if self.msgs[&id].1 == Self::MAX_DELIVERIES {
                self.msgs.remove(&id);
                self.dead.push(id);
                continue;
            }
            self.next_receipt += 1;
            let m = self.msgs.get_mut(&id).unwrap();
            *m = (now + Self::VISIBILITY, m.1 + 1, self.next_receipt);
            return Some((id, self.next_receipt));
        }
    }
    fn ack(&mut self, id: u64, receipt: u64) -> bool {
        // deliveries > 0: a message nobody has received has no receipt, not receipt 0
        let current = self
            .msgs
            .get(&id)
            .is_some_and(|m| m.1 > 0 && m.2 == receipt);
        if current {
            self.msgs.remove(&id);
        }
        current
    }
}
fn q5_queue() {
    let mut r = Rng(5);
    let mut unread = Queue::default();
    let id = unread.send();
    assert!(!unread.ack(id, 0) && unread.msgs.contains_key(&id));
    let (mut redeliveries, mut stale_acks) = (0, 0);
    for _ in 0..200 {
        let mut q = Queue::default();
        let ids: Vec<u64> = (0..30).map(|_| q.send()).collect();
        let poison = ids[r.below(30) as usize];
        let (mut now, mut processed, mut acked, mut working) =
            (0, HashMap::<u64, u32>::new(), HashSet::new(), Vec::new());
        while !q.msgs.is_empty() {
            now += r.below(4);
            if let Some((id, rec)) = q.receive(now) {
                // some consumers die (never finish), some are slower than the visibility timeout
                if id != poison && r.below(5) != 0 {
                    working.push((now + r.below(16), id, rec));
                }
            }
            working.retain(|&(done, id, rec)| {
                if done > now {
                    return true;
                }
                *processed.entry(id).or_default() += 1;
                if q.ack(id, rec) {
                    assert!(acked.insert(id), "a message is acked at most once");
                } else {
                    stale_acks += 1;
                }
                false
            });
        }
        redeliveries += processed.values().filter(|&&n| n > 1).count();
        let dead: HashSet<u64> = q.dead.iter().copied().collect();
        assert!(dead.contains(&poison), "the poison message is parked");
        assert!(acked.is_disjoint(&dead));
        assert!(
            ids.iter().all(|i| acked.contains(i) != dead.contains(i)),
            "nothing is lost"
        );
        assert!(acked.iter().all(|i| processed[i] >= 1));
    }
    assert!(redeliveries > 0 && stale_acks > 0);
    println!(
        "   200 chaos runs: nothing lost; {redeliveries} messages processed more than once; {stale_acks} stale acks rejected"
    );
}

// ---------------------------------------------------------------------------
// Q6. notification system
// ---------------------------------------------------------------------------
/// REQUIREMENTS: send email/push once per business event, retry provider failures, never spam on retries.
/// NUMBERS: 50 M/day ~ 600/s average, 10x peaks for campaigns -> queue absorbs the peak; provider quotas set the drain rate.
/// API: notify(event_id, user, template). DATA: outbox(key=(event_id,user,channel), state, attempts, next_at); provider message ids.
/// CORE: dedupe the REQUEST by key; retry with exponential backoff + jitter; pass the same key to the provider, because a timeout
///   does not tell you whether it sent. Give up after N attempts and record it.
/// FAILURES: lost response after a successful send (the case that creates duplicates); provider outage (circuit breaker, second provider).
/// TRADE-OFFS: if the provider has no idempotency key you must choose: possible duplicate (retry) or possible loss (do not).
/// REALLY TESTING: do you see the ambiguous timeout? WRONG: "mark as sent, then send" or "send, then mark" claimed to be exactly once.
/// FOLLOW-UP: user preferences, quiet hours, per-user rate caps, priority lanes so campaigns cannot delay password resets.
#[derive(Default)]
struct Provider {
    delivered: Vec<u64>,
    keys: HashSet<u64>,
    supports_keys: bool,
}
impl Provider {
    /// Err means "no response": the message may or may not have been delivered.
    fn send(&mut self, key: u64, r: &mut Rng) -> Result<(), ()> {
        match r.below(10) {
            0..=2 => Err(()), // failed before delivery
            n => {
                if !self.supports_keys || self.keys.insert(key) {
                    self.delivered.push(key);
                }
                if n <= 4 { Err(()) } else { Ok(()) } // delivered, but the response was lost
            }
        }
    }
}
/// Returns (keys given up on, send attempts).
fn deliver_all(requests: &[u64], p: &mut Provider, r: &mut Rng) -> (Vec<u64>, u32) {
    let (mut accepted, mut due) = (HashSet::new(), BinaryHeap::new());
    for &key in requests {
        if accepted.insert(key) {
            due.push(Reverse((0u64, key, 0u32)));
        }
    }
    let (mut gave_up, mut attempts) = (vec![], 0);
    while let Some(Reverse((at, key, n))) = due.pop() {
        attempts += 1;
        if p.send(key, r).is_err() {
            if n + 1 == 12 {
                gave_up.push(key);
            } else {
                let backoff = (1u64 << n.min(8)) * 100;
                due.push(Reverse((
                    at + backoff / 2 + r.below(backoff / 2 + 1),
                    key,
                    n + 1,
                )));
            }
        }
    }
    (gave_up, attempts)
}
fn q6_notifications() {
    let mut r = Rng(6);
    // upstream itself redelivers: every event arrives one to three times
    let requests: Vec<u64> = (0..2000u64)
        .flat_map(|k| std::iter::repeat_n(k, 1 + (k % 3) as usize))
        .collect();
    let mut with_keys = Provider {
        supports_keys: true,
        ..Default::default()
    };
    let (gave_up, attempts) = deliver_all(&requests, &mut with_keys, &mut r);
    let unique: HashSet<_> = with_keys.delivered.iter().collect();
    assert_eq!(
        unique.len(),
        with_keys.delivered.len(),
        "no user got the same notification twice"
    );
    assert!(
        (0..2000).all(|k| unique.contains(&k) || gave_up.contains(&k)),
        "every request is delivered or reported"
    );
    let mut without = Provider::default();
    deliver_all(&requests, &mut without, &mut r);
    let dupes = without.delivered.len() - without.delivered.iter().collect::<HashSet<_>>().len();
    assert!(dupes > 100);
    println!(
        "   {attempts} attempts for 2000 notifications, {} gave up; without a provider key: {dupes} duplicate sends",
        gave_up.len()
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q5 at-least-once queue", q5_queue),
        ("Q6 notifications", q6_notifications),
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
    fn an_unacked_message_comes_back_and_the_old_receipt_is_stale() {
        let mut q = Queue::default();
        let id = q.send();
        let (got, first) = q.receive(0).unwrap();
        assert_eq!(got, id);
        assert_eq!(q.receive(5), None, "invisible until the timeout");
        let (again, second) = q.receive(Queue::VISIBILITY).unwrap();
        assert_eq!(again, id);
        assert!(!q.ack(id, first), "the first consumer's receipt is stale");
        assert!(q.ack(id, second));
        assert_eq!(q.receive(1_000), None);
    }

    #[test]
    fn a_poison_message_goes_to_the_dead_letters() {
        let mut q = Queue::default();
        let id = q.send();
        for i in 0..u64::from(Queue::MAX_DELIVERIES) {
            assert!(q.receive(i * Queue::VISIBILITY).is_some());
        }
        assert_eq!(q.receive(1_000), None);
        assert_eq!(q.dead, [id]);
    }
}
