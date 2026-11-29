//! The registry and balancing checks: TTL expiry, probe hysteresis and generations at their exact thresholds;
//! power of two choices against random placement; and how few keys rendezvous hashing moves.

use crate::Rng;
use crate::discovery::{Balancer, Policy, Registry, consistent_pick};

pub fn registry_test() {
    let mut reg = Registry::default();
    let old = reg.register(1, 0);
    reg.register(2, 0);
    assert!(reg.heartbeat(1, old, 2999));
    assert_eq!(reg.healthy(2999), [1, 2]);
    assert_eq!(
        reg.healthy(3000),
        [1],
        "instance 2 expired exactly at its TTL"
    );
    assert!(
        !reg.heartbeat(2, 2, 3000),
        "a lapsed lease cannot be revived by a heartbeat"
    );
    reg.probe(1, false);
    reg.probe(1, false);
    reg.probe(1, true); // breaks the streak
    reg.probe(1, false);
    reg.probe(1, false);
    assert_eq!(reg.healthy(3001), [1], "only CONSECUTIVE failures count");
    reg.probe(1, false);
    assert!(reg.healthy(3001).is_empty());
    reg.probe(1, true);
    assert!(reg.healthy(3001).is_empty());
    reg.probe(1, true);
    assert_eq!(reg.healthy(3001), [1]);
    let new = reg.register(1, 4000); // the process restarted
    assert!(
        !reg.deregister(1, old),
        "the old process's late shutdown must not remove the new one"
    );
    assert!(!reg.heartbeat(1, old, 4001));
    assert_eq!(reg.healthy(4001), [1]);
    assert!(reg.deregister(1, new) && reg.healthy(4001).is_empty());
    println!(
        "  TTL expiry, probe hysteresis and generation checks behave exactly at their thresholds"
    );
}

pub fn balancing_test() {
    let ids: Vec<u32> = (0..50).collect();
    let mut r = Rng(3);
    let (mut p2c_wins, mut ties, mut sum_max) = (0, 0, [0u64; 2]);
    for _ in 0..2000 {
        let mut max = [0u64; 2];
        for (slot, policy) in [Policy::Random, Policy::PowerOfTwo].into_iter().enumerate() {
            let mut load = vec![0u64; 50];
            let mut b = Balancer { policy, cursor: 0 };
            for _ in 0..500 {
                let c = b.pick(&ids, &|c| load[c as usize], &mut r).unwrap();
                load[c as usize] += 1;
            }
            max[slot] = *load.iter().max().unwrap();
            sum_max[slot] += max[slot];
        }
        p2c_wins += u32::from(max[1] < max[0]);
        ties += u32::from(max[1] == max[0]);
    }
    assert!(
        p2c_wins >= 1990 && ties <= 10,
        "P2C beat random in {p2c_wins}/2000 trials ({ties} ties)"
    );
    let (random, p2c) = (sum_max[0] as f64 / 2000.0, sum_max[1] as f64 / 2000.0);
    assert!(
        p2c < 12.5 && random > 15.0,
        "mean max load with a mean of 10: random {random:.2}, P2C {p2c:.2}"
    );
    println!(
        "  500 requests on 50 instances, 2000 trials: mean max load random {random:.2} vs P2C {p2c:.2}; P2C better in {p2c_wins}, tied in {ties}"
    );

    // round robin is exactly fair; least-connections routes around a slow instance
    let mut rr = Balancer {
        policy: Policy::RoundRobin,
        cursor: 0,
    };
    let mut counts = [0; 4];
    (0..400).for_each(|_| counts[rr.pick(&[0, 1, 2, 3], &|_| 0, &mut r).unwrap() as usize] += 1);
    assert_eq!(counts, [100; 4]);
    let mut lc = Balancer {
        policy: Policy::LeastConnections,
        cursor: 0,
    };
    assert_eq!(
        lc.pick(&[0, 1, 2], &|c| [5, 1, 9][c as usize], &mut r),
        Some(1)
    );
    assert_eq!(lc.pick(&[], &|_| 0, &mut r), None);

    let all: Vec<u32> = (0..10).collect();
    let without_3: Vec<u32> = all.iter().copied().filter(|&c| c != 3).collect();
    let moved = (0..10_000u64)
        .filter(|&k| consistent_pick(&all, k) != consistent_pick(&without_3, k))
        .inspect(|&k| assert_eq!(consistent_pick(&all, k), Some(3)))
        .count();
    assert!((800..1200).contains(&moved), "{moved}");
    println!(
        "  consistent hashing: removing 1 of 10 instances moved {moved}/10000 keys, all of them its own"
    );
}
