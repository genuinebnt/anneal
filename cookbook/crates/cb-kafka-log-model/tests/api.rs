//! The public API, used the way a reader would use it: append to a partition log, read it back, compact it, and
//! split partitions among a group's members.

use std::collections::BTreeSet;

use kafka_log_model::{Assignor, OutOfRange, PartitionLog, assign};

#[test]
fn offsets_survive_compaction_and_the_state_stays_the_same() {
    let mut log = PartitionLog::new(2);
    for (i, (k, v)) in [
        (1, Some(10)),
        (2, Some(20)),
        (1, Some(11)),
        (2, None),
        (3, Some(30)),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            log.append(Some(k), v, i as u64),
            i as u64,
            "offsets count up from 0"
        );
    }
    let state = log.materialize();
    assert_eq!(
        state.into_iter().collect::<Vec<_>>(),
        [(1, 11), (3, 30)],
        "a tombstone deletes key 2"
    );
    log.compact(true);
    assert_eq!(log.materialize().len(), 2);
    let offsets: Vec<u64> = log.all().iter().map(|r| r.offset).collect();
    assert_eq!(
        offsets,
        [2, 4],
        "the latest of each key is kept under its old offset"
    );
    assert_eq!(
        log.read(3, 10, 5).unwrap()[0].offset,
        4,
        "a read lands on the next surviving offset"
    );
}

#[test]
fn retention_deletes_whole_segments_and_says_so() {
    let mut log = PartitionLog::new(3);
    for t in 0..9 {
        log.append(None, Some(t), t);
    }
    assert_eq!(
        log.retain(100, 10, 1_000),
        2,
        "two closed segments are too old; the active one stays"
    );
    assert_eq!(log.log_start(), 6);
    assert_eq!(log.read(0, 1, 9), Err(OutOfRange { log_start: 6 }));
}

#[test]
fn range_and_round_robin_give_every_partition_one_owner() {
    let members: BTreeSet<u32> = [4, 7].into();
    let range = assign(Assignor::Range, &members, 5);
    assert_eq!(range[&4], [0, 1, 2]);
    assert_eq!(range[&7], [3, 4]);
    let rr = assign(Assignor::RoundRobin, &members, 5);
    assert_eq!(rr[&4], [0, 2, 4]);
    assert_eq!(rr[&7], [1, 3]);
}
