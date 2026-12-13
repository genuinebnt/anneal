//! The delivery checks: seeded schedules of produce, poll, join, leave and crash, then a drain and a model
//! checker for each mode, and the topic-level invariants every run must keep.

use std::collections::{HashMap, HashSet};

use crate::Rng;
use crate::group::{Assignor, Group, Mode, Sink, poll};
use crate::log::PartitionLog;
use crate::topic::{Producer, Topic};

struct SimStats {
    produced: usize,
    duplicates: usize,
    lost: usize,
    rebalances: u32,
    crashes: usize,
}

/// a seeded random schedule of produce / poll / join / leave / crash, then drain and run the global model checker
fn simulate(seed: u64, mode: Mode, assignor: Assignor, steps: usize) -> SimStats {
    const P: usize = 4;
    let mut rng = Rng::new(seed);
    let mut topic = Topic::new(P, 8);
    let mut producer = Producer::new(seed, true, P);
    let mut group = Group::new("g", "events", assignor, P);
    let mut sink = Sink::new(P, mode == Mode::EffectivelyOnce);
    let (mut next_member, mut counter, mut crashes) = (0u32, 0u64, 0);
    group.join(next_member);
    next_member += 1;
    for _ in 0..steps {
        match rng.below(100) {
            0..40 => {
                let key = if rng.chance(20) {
                    None
                } else {
                    Some(rng.below(10) as u32)
                };
                let lost_acks = u32::from(rng.chance(15));
                producer.send(&mut topic, &vec![(key, Some(counter))], counter, lost_acks);
                counter += 1;
            }
            40..75 => {
                let ms: Vec<u32> = group.members.iter().copied().collect();
                if !ms.is_empty() {
                    let m = ms[rng.below(ms.len() as u64) as usize];
                    if poll(&mut group, &topic, &mut sink, m, mode, &mut rng, 10) {
                        crashes += 1;
                        group.leave(m);
                    }
                }
            }
            75..85 => {
                group.join(next_member);
                next_member += 1;
            }
            _ => {
                let ms: Vec<u32> = group.members.iter().copied().collect();
                if ms.len() > 1 {
                    group.leave(ms[rng.below(ms.len() as u64) as usize]);
                }
            }
        }
        for p in 0..P {
            assert!(
                group.committed(p) <= topic.hw(p),
                "committed offset beyond the high watermark"
            );
        }
    }
    drain_and_check(&mut group, &topic, &mut sink, mode, &mut rng, assignor);
    check_topic(&topic, counter);
    let mut stats = SimStats {
        produced: topic.parts.iter().map(PartitionLog::len).sum(),
        duplicates: 0,
        lost: 0,
        rebalances: group.generation,
        crashes,
    };
    for p in 0..P {
        stats.duplicates += sink.delivered[p].len() - sink.effects[p].len()
            + sink.effects[p].len().saturating_sub(topic.hw(p) as usize);
        stats.lost += (topic.hw(p) as usize)
            .saturating_sub(sink.effects[p].iter().collect::<HashSet<_>>().len());
    }
    stats
}

fn drain_and_check(
    g: &mut Group,
    t: &Topic,
    sink: &mut Sink,
    mode: Mode,
    rng: &mut Rng,
    _a: Assignor,
) {
    if g.members.is_empty() {
        g.join(1_000);
    }
    loop {
        let ms: Vec<u32> = g.members.iter().copied().collect();
        for &m in &ms {
            assert!(!poll(g, t, sink, m, mode, rng, 0));
        }
        if (0..g.parts).all(|p| g.committed(p) == t.hw(p)) {
            break;
        }
    }
    for p in 0..g.parts {
        let hw = t.hw(p);
        match mode {
            Mode::AtLeastOnce => {
                // first deliveries must be 0,1,2,... in order (no loss, order preserved); anything else is a replay
                let mut next = 0;
                for &o in &sink.delivered[p] {
                    if o == next {
                        next += 1;
                    } else {
                        assert!(
                            o < next,
                            "p{p}: offset {o} delivered before {next}: a record was LOST"
                        );
                    }
                }
                assert_eq!(next, hw);
            }
            Mode::EffectivelyOnce => assert_eq!(
                sink.effects[p],
                (0..hw).collect::<Vec<_>>(),
                "exactly once, in order"
            ),
            Mode::AtMostOnce => assert!(
                sink.delivered[p].windows(2).all(|w| w[0] < w[1]),
                "never redelivered"
            ),
        }
    }
}

/// topic-level invariants: a key lives in one partition, per-key values increase in log order, the idempotent producer left no dupes
pub(crate) fn check_topic(t: &Topic, produced: u64) {
    let mut home: HashMap<u32, usize> = HashMap::new();
    let mut values = HashSet::new();
    for (p, log) in t.parts.iter().enumerate() {
        let mut last: HashMap<u32, u64> = HashMap::new();
        for r in log.all() {
            assert!(
                values.insert(r.value.unwrap()),
                "duplicate value {:?}: idempotent producer failed",
                r.value
            );
            if let Some(k) = r.key {
                assert_eq!(
                    *home.entry(k).or_insert(p),
                    p,
                    "key {k} appears in two partitions"
                );
                let prev = last.insert(k, r.value.unwrap());
                assert!(
                    prev.is_none_or(|x| x < r.value.unwrap()),
                    "per-key order violated"
                );
            }
        }
    }
    assert_eq!(
        values.len() as u64,
        produced,
        "every produced record is in the log exactly once"
    );
}

/// 300 seeded schedules for each delivery mode. At-least-once must redeliver and never lose, at-most-once must lose
/// and never redeliver, and effectively-once must never lose.
pub fn check_delivery_modes() {
    for (mode, name) in [
        (Mode::AtLeastOnce, "at-least-once"),
        (Mode::AtMostOnce, "at-most-once"),
        (Mode::EffectivelyOnce, "effectively-once"),
    ] {
        let mut total = SimStats {
            produced: 0,
            duplicates: 0,
            lost: 0,
            rebalances: 0,
            crashes: 0,
        };
        for seed in 1..=300 {
            let assignor = if seed % 2 == 0 {
                Assignor::Range
            } else {
                Assignor::RoundRobin
            };
            let s = simulate(seed, mode, assignor, 400);
            total.produced += s.produced;
            total.duplicates += s.duplicates;
            total.lost += s.lost;
            total.rebalances += s.rebalances;
            total.crashes += s.crashes;
        }
        println!(
            "{name:>16}: {} records, {} rebalances, {} crashes -> {} redeliveries, {} lost",
            total.produced, total.rebalances, total.crashes, total.duplicates, total.lost
        );
        match mode {
            Mode::AtLeastOnce => assert!(total.duplicates > 0 && total.lost == 0),
            Mode::AtMostOnce => assert!(total.lost > 0 && total.duplicates == 0),
            Mode::EffectivelyOnce => assert_eq!(total.lost, 0),
        }
    }
}
