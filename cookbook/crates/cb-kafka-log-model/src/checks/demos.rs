//! The three small demos that open the output: where keys land, what idempotence saves, and how a group
//! rebalances when a member leaves.

use std::collections::HashMap;

use crate::checks::delivery::check_topic;
use crate::group::{Assignor, Group, check_assignment};
use crate::topic::{ProduceError, Producer, Topic};

#[allow(clippy::unnecessary_literal_unwrap)] // `key` is built as an `Option` to match the producer's batch type
pub fn demo_partitioning() {
    let mut topic = Topic::new(3, 4);
    let mut prod = Producer::new(1, true, 3);
    let mut owner: HashMap<u32, usize> = HashMap::new();
    for i in 0..30u64 {
        let key = Some((i % 5) as u32);
        let p = prod.send(&mut topic, &vec![(key, Some(i))], i, 0);
        assert_eq!(*owner.entry(key.unwrap()).or_insert(p), p);
    }
    let rr: Vec<usize> = (0..6).map(|_| prod.partitioner.pick(None)).collect();
    println!(
        "partitioner: keys 0..5 -> partitions {:?}; null keys round-robin {rr:?}",
        (0..5).map(|k| owner[&k]).collect::<Vec<_>>()
    );
    check_topic(&topic, 30);
}

pub fn demo_idempotence() {
    for idempotent in [false, true] {
        let mut topic = Topic::new(1, 100);
        let mut prod = Producer::new(7, idempotent, 1);
        for i in 0..10u64 {
            prod.send(
                &mut topic,
                &vec![(Some(1), Some(i)), (Some(1), Some(100 + i))],
                i,
                if i % 3 == 0 { 2 } else { 0 },
            );
        }
        println!(
            "idempotent={idempotent}: 20 records sent with retried batches -> log holds {}",
            topic.parts[0].len()
        );
        assert_eq!(
            topic.parts[0].len(),
            if idempotent { 20 } else { 20 + 4 * 2 * 2 }
        );
    }
    let mut t = Topic::new(1, 10);
    t.append_batch(0, Some((1, 0)), &vec![(None, Some(1))], 0)
        .unwrap();
    assert_eq!(
        t.append_batch(0, Some((1, 5)), &vec![(None, Some(2))], 0),
        Err(ProduceError::OutOfOrderSequence {
            expected: 1,
            got: 5
        })
    );
}

pub fn demo_rebalance() {
    for kind in [Assignor::Range, Assignor::RoundRobin] {
        let mut g = Group::new("g", "t", kind, 7);
        for m in 0..3 {
            g.join(m);
        }
        println!(
            "{kind:?}: 7 partitions over 3 members -> {:?}",
            g.assignment
        );
        g.leave(1);
        check_assignment(&g.assignment, 7);
        println!(
            "{kind:?}: after member 1 leaves (generation {}) -> {:?}",
            g.generation, g.assignment
        );
    }
}
