//! Where a request can go. DISCOVER: instances hold a TTL lease that heartbeats renew; probes eject and restore
//! them after a run of consecutive results; a new registration gets a new generation, so the old process's late
//! messages are ignored. BALANCE: random, round robin, least in-flight, power of two choices, and rendezvous hashing.

use std::collections::BTreeMap;

use crate::{Rng, mix};

struct Lease {
    generation: u64,
    expires_at: u64,
    healthy: bool,
    streak: u32, // consecutive probe results that disagree with `healthy`
}

/// The service registry: one lease per instance id.
#[derive(Default)]
pub struct Registry {
    instances: BTreeMap<u32, Lease>,
    next_generation: u64,
}

impl Registry {
    const TTL: u64 = 3000;
    const UNHEALTHY_AFTER: u32 = 3;
    const HEALTHY_AFTER: u32 = 2;
    pub fn register(&mut self, id: u32, now: u64) -> u64 {
        self.next_generation += 1;
        self.instances.insert(
            id,
            Lease {
                generation: self.next_generation,
                expires_at: now + Self::TTL,
                healthy: true,
                streak: 0,
            },
        );
        self.next_generation
    }
    /// False means "your lease is gone: register again".
    pub fn heartbeat(&mut self, id: u32, generation: u64, now: u64) -> bool {
        match self.instances.get_mut(&id) {
            Some(l) if l.generation == generation && l.expires_at > now => {
                l.expires_at = now + Self::TTL;
                true
            }
            _ => false,
        }
    }
    pub fn deregister(&mut self, id: u32, generation: u64) -> bool {
        let ours = self
            .instances
            .get(&id)
            .is_some_and(|l| l.generation == generation);
        if ours {
            self.instances.remove(&id);
        }
        ours
    }
    pub fn probe(&mut self, id: u32, ok: bool) {
        if let Some(l) = self.instances.get_mut(&id) {
            if ok == l.healthy {
                l.streak = 0;
                return;
            }
            l.streak += 1;
            if l.streak
                >= if l.healthy {
                    Self::UNHEALTHY_AFTER
                } else {
                    Self::HEALTHY_AFTER
                }
            {
                l.healthy = ok;
                l.streak = 0;
            }
        }
    }
    /// Expiry is evaluated on READ, so a missed sweeper run can never hand out a dead instance.
    pub fn healthy(&self, now: u64) -> Vec<u32> {
        self.instances
            .iter()
            .filter(|(_, l)| l.healthy && l.expires_at > now)
            .map(|(&id, _)| id)
            .collect()
    }
}

// ---- 4. load balancing

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Policy {
    Random,
    RoundRobin,
    LeastConnections,
    PowerOfTwo,
}
pub(crate) struct Balancer {
    pub(crate) policy: Policy,
    pub(crate) cursor: usize,
}

impl Balancer {
    pub(crate) fn pick(
        &mut self,
        candidates: &[u32],
        load: &dyn Fn(u32) -> u64,
        r: &mut Rng,
    ) -> Option<u32> {
        let n = candidates.len();
        if n == 0 {
            return None;
        }
        Some(match self.policy {
            Policy::Random => candidates[r.below(n as u64) as usize],
            Policy::RoundRobin => {
                self.cursor += 1;
                candidates[(self.cursor - 1) % n]
            }
            Policy::LeastConnections => *candidates.iter().min_by_key(|&&c| load(c))?,
            Policy::PowerOfTwo if n == 1 => candidates[0],
            Policy::PowerOfTwo => {
                let a = r.below(n as u64) as usize;
                let b = (a + 1 + r.below(n as u64 - 1) as usize) % n; // always two DIFFERENT candidates
                let (a, b) = (candidates[a], candidates[b]);
                if load(b) < load(a) { b } else { a }
            }
        })
    }
}

/// Rendezvous (highest random weight) hashing: sticky by key, and removing an instance moves only that instance's keys.
pub fn consistent_pick(candidates: &[u32], key: u64) -> Option<u32> {
    candidates
        .iter()
        .copied()
        .max_by_key(|&c| (mix(key ^ mix(u64::from(c) + 1)), c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p2c_always_compares_two_different_instances() {
        let mut b = Balancer {
            policy: Policy::PowerOfTwo,
            cursor: 0,
        };
        let mut r = Rng(9);
        // instance 0 is idle, 1 is busy: of any two different instances, the idle one wins
        assert!((0..100).all(|_| b.pick(&[0, 1], &|c| [0, 5][c as usize], &mut r) == Some(0)));
        assert_eq!(b.pick(&[4], &|_| 0, &mut r), Some(4));
    }

    #[test]
    fn a_probe_failure_streak_must_be_consecutive() {
        let mut reg = Registry::default();
        reg.register(1, 0);
        for ok in [false, false, true, false, false] {
            reg.probe(1, ok);
        }
        assert_eq!(reg.healthy(1), [1]);
    }
}
