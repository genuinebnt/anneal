//! RECIPE 5274 (interview): "design it, then code the core": leader election with a lease and fencing tokens, and Snowflake ids that are unique without coordination.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_leases_and_ids
//! COMMON USES: leases, Snowflake IDs.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 6 of 8 of the design questions. Before: systems_design_in_code_pubsub_and_scheduler.rs (Q9-Q10). Next: systems_design_in_code_streams_and_logs.rs (Q13-Q14).
//!
//! QUESTION BANK
//! Q11. Design leader election with a lease. Why is the lease alone not enough? [Hard] [asked: common]
//! Q12. Design a distributed unique ID generator (Snowflake). [Medium] [asked: very common]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread;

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
// Q11. leader election with a lease
// ---------------------------------------------------------------------------
/// REQUIREMENTS: at most one effective writer; failover within seconds when the leader dies.
/// NUMBERS: lease 10 s, renew every 3 s -> ~0.3 writes/s on the coordination store per group; worst failover ~10 s + election.
/// API: acquire(node, now) -> token?; write(token, value). DATA: lease(holder, expires_at, token) updated by compare-and-set.
/// CORE: the token increases on every NEW grant, and the PROTECTED RESOURCE rejects any token lower than the highest it has seen.
///   The lease alone is not safe: a leader can pause (GC, VM migration) after checking its lease and write after it expired.
/// FAILURES: clock skew (compare durations on the store's clock); the store itself must be linearisable (that is Raft/Paxos' job).
/// TRADE-OFFS: short leases fail over fast and flap under load.
/// REALLY TESTING: fencing. WRONG: "the leader checks the lease is still valid before writing".
/// FOLLOW-UP: what if the resource cannot check tokens? Then you only have probabilistic mutual exclusion.
#[derive(Default)]
struct LeaseStore {
    holder: Option<(u32, u64)>, // (node, expires_at)
    token: u64,
}
impl LeaseStore {
    fn acquire(&mut self, node: u32, now: u64) -> Option<u64> {
        match self.holder {
            Some((h, exp)) if exp > now && h != node => None,
            Some((h, exp)) if exp > now && h == node => {
                self.holder = Some((node, now + 10)); // renewal keeps the token
                Some(self.token)
            }
            _ => {
                self.token += 1;
                self.holder = Some((node, now + 10));
                Some(self.token)
            }
        }
    }
}
#[derive(Default)]
struct Resource {
    highest: u64,
    accepted: Vec<u64>,
}
impl Resource {
    fn write(&mut self, token: u64, fenced: bool) -> bool {
        if fenced && token < self.highest {
            return false;
        }
        self.highest = self.highest.max(token);
        self.accepted.push(token);
        true
    }
}
/// Writes accepted after a write with a HIGHER token had been accepted (not only the first one after it).
fn stale_writes(accepted: &[u64]) -> usize {
    let mut highest = 0;
    accepted
        .iter()
        .filter(|&&t| {
            highest = t.max(highest);
            t < highest
        })
        .count()
}
/// Returns (stale writes accepted, writes rejected).
fn lease_chaos(seed: u64, fenced: bool) -> (usize, usize) {
    let mut r = Rng(seed);
    let (mut store, mut res, mut now, mut rejected) =
        (LeaseStore::default(), Resource::default(), 0, 0);
    let mut believes = [None::<u64>; 3]; // the token each node thinks it holds; a paused node never re-checks
    for _ in 0..300 {
        now += r.below(5);
        let n = r.below(3) as usize;
        if r.below(2) == 0 {
            if let Some(t) = store.acquire(n as u32, now) {
                believes[n] = Some(t);
            }
        } else if let Some(t) = believes[n] {
            rejected += usize::from(!res.write(t, fenced));
        }
    }
    (stale_writes(&res.accepted), rejected)
}
fn q11_lease() {
    assert_eq!(stale_writes(&[1, 2, 1, 1, 2, 3, 2]), 3);
    let (mut unfenced_stale, mut fenced_rejected) = (0, 0);
    for seed in 0..500 {
        unfenced_stale += lease_chaos(seed, false).0;
        let (stale, rejected) = lease_chaos(seed, true);
        assert_eq!(
            stale, 0,
            "a fenced resource never goes back to an older leader"
        );
        fenced_rejected += rejected;
    }
    assert!(unfenced_stale > 0 && fenced_rejected > 0);
    println!(
        "   500 schedules: unfenced accepted {unfenced_stale} writes from an older leader after a newer one; fenced accepted 0"
    );
}

// ---------------------------------------------------------------------------
// Q12. Snowflake IDs
// ---------------------------------------------------------------------------
/// REQUIREMENTS: 64-bit ids, unique across nodes, roughly time ordered, no coordination per id.
/// NUMBERS: 41 bits of ms ~ 69 years; 10 bits = 1024 nodes; 12 bits = 4096 ids/ms/node ~ 4 M/s/node.
/// API: next_id(). DATA: (last_ms, sequence) per generator; node id assigned at boot (must be unique: lease it).
/// CORE: [0][41 ms][10 node][12 seq]. Sequence overflow waits for the next millisecond. A clock that moved BACKWARDS is refused.
/// FAILURES: NTP step backwards; two processes with the same node id; restart within the same ms (persist last_ms or wait).
/// TRADE-OFFS: time order helps B-tree inserts but makes a hot right-most page and leaks creation time and volume.
/// REALLY TESTING: clock assumptions. WRONG: "wall clocks only move forward". Ids are NOT totally ordered by creation across nodes.
/// FOLLOW-UP: compare UUIDv4, UUIDv7, database sequences with block allocation.
#[derive(Debug, PartialEq)]
enum IdError {
    ClockBackwards,
    SequenceExhausted,
}
struct Snowflake {
    node: u64,
    last_ms: u64,
    seq: u64,
}
impl Snowflake {
    fn next(&mut self, now_ms: u64) -> Result<u64, IdError> {
        if now_ms < self.last_ms {
            return Err(IdError::ClockBackwards);
        }
        if now_ms == self.last_ms {
            if self.seq == 4095 {
                return Err(IdError::SequenceExhausted); // the caller waits for the next millisecond
            }
            self.seq += 1;
        } else {
            (self.last_ms, self.seq) = (now_ms, 0);
        }
        assert!(now_ms < 1 << 41 && self.node < 1024);
        Ok(now_ms << 22 | self.node << 12 | self.seq)
    }
}
fn q12_snowflake() {
    let mut g = Snowflake {
        node: 5,
        last_ms: 0,
        seq: 0,
    };
    let first: Vec<u64> = (0..4096).map(|_| g.next(1000).unwrap()).collect();
    assert!(first.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(g.next(1000), Err(IdError::SequenceExhausted));
    assert!(g.next(1001).unwrap() > first[4095]);
    assert_eq!(g.next(900), Err(IdError::ClockBackwards));
    // 8 threads share 4 generators; a shared virtual clock advances only when a generator is exhausted
    let clock = Arc::new(std::sync::atomic::AtomicU64::new(1));
    let gens: Arc<Vec<Mutex<Snowflake>>> = Arc::new(
        (0..4)
            .map(|n| {
                Mutex::new(Snowflake {
                    node: n,
                    last_ms: 0,
                    seq: 0,
                })
            })
            .collect(),
    );
    let hs: Vec<_> = (0..8)
        .map(|t| {
            let (clock, gens) = (clock.clone(), gens.clone());
            thread::spawn(move || {
                let mut out = Vec::with_capacity(20_000);
                while out.len() < 20_000 {
                    let mut g = gens[t % 4].lock().unwrap();
                    // read the clock while holding the lock, so one generator never sees it go backwards
                    let now = clock.load(std::sync::atomic::Ordering::SeqCst);
                    match g.next(now) {
                        Ok(id) => out.push(id),
                        Err(IdError::SequenceExhausted) => {
                            clock.fetch_max(now + 1, std::sync::atomic::Ordering::SeqCst);
                        }
                        Err(e) => panic!("{e:?}"),
                    }
                }
                assert!(
                    out.windows(2).all(|w| w[0] < w[1]),
                    "each caller sees increasing ids"
                );
                out
            })
        })
        .collect();
    let all: Vec<u64> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), 160_000);
    println!("   160000 ids from 8 threads on 4 nodes: all unique, increasing per caller");
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q11 leader lease + fencing", q11_lease),
        ("Q12 Snowflake ids", q12_snowflake),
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
    fn a_new_lease_gets_a_higher_token_and_fencing_rejects_the_old_one() {
        let mut l = LeaseStore::default();
        assert_eq!(l.acquire(1, 0), Some(1));
        assert_eq!(l.acquire(2, 5), None, "held by node 1");
        assert_eq!(l.acquire(1, 8), Some(1), "renewal keeps the token");
        assert_eq!(l.acquire(2, 18), Some(2), "expired: a new token");
        let mut r = Resource::default();
        assert!(r.write(2, true));
        assert!(!r.write(1, true), "the old leader is fenced off");
        assert_eq!(stale_writes(&[1, 2, 1, 3, 2]), 2);
    }

    #[test]
    fn snowflake_ids_grow_and_refuse_a_full_millisecond_or_a_clock_step_back() {
        let mut s = Snowflake {
            node: 3,
            last_ms: 0,
            seq: 0,
        };
        let ids: Vec<u64> = (0..4096).map(|_| s.next(7).unwrap()).collect();
        assert!(ids.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(s.next(7), Err(IdError::SequenceExhausted));
        let later = s.next(8).unwrap();
        assert!(later > ids[4095]);
        assert_eq!(s.next(6), Err(IdError::ClockBackwards));
    }
}
