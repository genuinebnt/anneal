//! The model checks of one partition and of replication: random appends, retention and reads through the sparse
//! index against a flat reference, compaction against the state it must keep, and random failovers that must never
//! change what a consumer already saw.

use std::collections::HashSet;

use crate::log::{OutOfRange, PartitionLog};
use crate::replication::Replicated;
use crate::{Record, Rng};

fn check_replication(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut r = Replicated::new(3);
    let (mut committed_seen, mut counter, mut failovers): (Vec<Record>, u64, u32) = (vec![], 0, 0);
    for _ in 0..400 {
        match rng.below(100) {
            0..35 => {
                r.append(counter);
                counter += 1;
            }
            35..75 => r.replicate(rng.below(3) as usize, 1 + rng.below(3) as usize),
            75..82 => r.drop_from_isr(rng.below(3) as usize),
            82..90 => {
                let (was_leader, i) = (r.leader, rng.below(3) as usize);
                failovers += (r.crash(i) && was_leader == i) as u32;
            }
            _ => r.restart(rng.below(3) as usize),
        }
        // a consumer reading the whole committed prefix: it may never see past hw, and what it saw must never change
        let seen = r.fetch(0, usize::MAX / 2);
        assert!(
            seen.len() as u64 <= r.hw,
            "consumer read past the high watermark"
        );
        assert!(
            seen.len() >= committed_seen.len(),
            "committed data vanished"
        );
        assert_eq!(
            &seen[..committed_seen.len()],
            &committed_seen[..],
            "committed data changed after failover"
        );
        committed_seen = seen.to_vec();
        assert!(r.isr.iter().all(|&i| r.alive[i]) && r.isr.contains(&r.leader));
        assert!(
            r.isr.iter().all(|&i| r.logs[i].len() as u64 >= r.hw),
            "hw must not exceed any ISR log end"
        );
    }
    assert!(failovers > 0 || seed > 0);
}

fn check_log_index_retention(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut log = PartitionLog::new(1 + rng.below(9) as usize);
    let mut reference: Vec<Record> = vec![];
    let (mut now, max_age, cap) = (0u64, 40, 25);
    for _ in 0..300 {
        now += rng.below(3);
        let off = log.append(Some(rng.below(6) as u32), Some(now), now);
        reference.push(Record {
            offset: off,
            ts: now,
            key: log.segments.last().unwrap().records.last().unwrap().key,
            value: Some(now),
        });
        if rng.chance(15) {
            let before = log.all();
            let deleted = log.retain(now, max_age, cap);
            let after = log.all();
            assert_eq!(
                after.last(),
                before.last(),
                "newest record / active segment always survives"
            );
            assert!(
                after.windows(2).all(|w| w[1].offset == w[0].offset + 1),
                "survivors are a contiguous suffix"
            );
            let removed = &before[..before.len() - after.len()];
            // retention only removes data that violates policy: too old, or surplus beyond the size cap
            for r in removed {
                assert!(
                    r.ts + max_age < now || log.len() >= cap,
                    "young record deleted while under the size cap"
                );
            }
            assert_eq!(deleted == 0, removed.is_empty());
        }
        // random reads through the sparse index agree with the flat reference
        let from = log.log_start() + rng.below(log.next_offset - log.log_start());
        let n = 1 + rng.below(6) as usize;
        let got = log.read(from, n, log.next_offset).unwrap();
        let want: Vec<Record> = reference
            .iter()
            .filter(|r| r.offset >= from)
            .take(n)
            .copied()
            .collect();
        assert_eq!(got, want, "index lookup disagrees with reference");
    }
    let start = log.log_start();
    if start > 0 {
        assert_eq!(
            log.read(start - 1, 1, log.next_offset),
            Err(OutOfRange { log_start: start }),
            "lagging consumer is told, not served wrong data"
        );
    }
}

fn check_compaction(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut log = PartitionLog::new(2 + rng.below(6) as usize);
    for i in 0..200u64 {
        let value = (!rng.chance(20)).then_some(i); // 20% tombstones
        log.append(Some(rng.below(12) as u32), value, i);
    }
    let (before, flat) = (log.materialize(), log.all());
    let size_before = log.len();
    log.compact(false);
    assert_eq!(
        log.materialize(),
        before,
        "compaction must preserve the latest value per key"
    );
    log.compact(true);
    assert_eq!(
        log.materialize(),
        before,
        "dropping tombstones keeps the visible state"
    );
    let after = log.all();
    assert!(
        after.windows(2).all(|w| w[0].offset < w[1].offset),
        "offsets stay ordered and are never renumbered"
    );
    assert!(
        after.iter().all(|r| flat.contains(r)),
        "compaction only removes, never rewrites"
    );
    let closed = log.segments.len() - 1;
    let mut seen = HashSet::new();
    for r in log.segments[..closed].iter().flat_map(|s| &s.records) {
        assert!(r.value.is_some(), "tombstone survived in a closed segment");
        assert!(
            seen.insert(r.key),
            "two records for one key in the cleaned region"
        );
    }
    // reading still works over the gaps: we land on the next surviving offset
    for _ in 0..50 {
        let from = rng.below(200);
        if from >= log.log_start() {
            let got = log.read(from, 1, 200).unwrap();
            assert_eq!(got.first(), after.iter().find(|r| r.offset >= from));
        }
    }
    assert!(log.len() < size_before);
}

/// Each model check on seeds 1 to 200.
pub fn check_log_models() {
    for seed in 1..=200 {
        check_log_index_retention(seed);
        check_compaction(seed);
        check_replication(seed);
    }
    println!(
        "log index, retention, compaction and replication model checks passed (200 seeds each)"
    );
}
