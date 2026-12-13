//! RECIPE 5270 (interview): "design it, then code the core": a distributed cache on a consistent-hash ring with replicas, and a key-value store that survives a crash through its write-ahead log.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_cache_and_wal
//! COMMON USES: Memcached/Redis clusters, WAL-backed stores.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 2 of 8 of the design questions. Before: systems_design_in_code.rs (Q1-Q2). Next: systems_design_in_code_queues_and_notifications.rs (Q5-Q6).
//!
//! TRY NEXT:
//!   - [S] In Q4 remove the checksum comparison from `replay`. Predict which crash test fails first: truncation or bit flip?
//!
//! QUESTION BANK
//! Q3. Design a distributed cache with consistent hashing and replication. [Medium] [asked: very common]
//! Q4. Design a key-value store that survives a crash; code the write-ahead log. [Hard] [asked: very common]

use std::collections::{BTreeMap, HashSet};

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
/// A stable hash (FNV-1a + a finalizer): placement must not change between processes, which rules out `RandomState`.
fn hash(s: &str) -> u64 {
    mix(s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    }))
}

// ---------------------------------------------------------------------------
// Q3. distributed cache
// ---------------------------------------------------------------------------
/// REQUIREMENTS: get/set with TTL across N nodes; adding or losing a node must not remap most keys; survive one node loss without a cold cache.
/// NUMBERS: 1 M reads/s, 100 GB hot set, 32 GB per node -> 4 nodes for data, x3 replicas -> 12+. At 100k ops/s/node, reads need 10+.
/// API: get(key), set(key, value, ttl), delete(key). DATA: ring of (hash -> node) with V virtual points per node; value + expiry per node.
/// CORE: walk clockwise from hash(key), collect the first R DISTINCT nodes. Modulo hashing remaps ~ n/(n+1) of keys on a resize.
/// FAILURES: dead node (read the next replica); stampede on a hot expired key (singleflight, jittered TTL); a replica that missed a
///   delete serves stale data after rejoining (flush on rejoin, or versions + TTL).
/// TRADE-OFFS: more virtual points = better balance but a bigger ring. A cache may lose data; do not turn it into the source of truth.
/// REALLY TESTING: why consistent hashing, with a number. WRONG: replicas chosen as "next points" without skipping the same node.
/// FOLLOW-UP: bounded-load consistent hashing; rendezvous hashing (no ring, O(nodes) per lookup).
struct Ring {
    points: BTreeMap<u64, u32>,
    vnodes: u32,
}
impl Ring {
    fn new(nodes: impl Iterator<Item = u32>, vnodes: u32) -> Self {
        let mut r = Ring {
            points: BTreeMap::new(),
            vnodes,
        };
        nodes.for_each(|n| r.add(n));
        r
    }
    fn add(&mut self, node: u32) {
        for v in 0..self.vnodes {
            self.points.insert(hash(&format!("node-{node}-{v}")), node);
        }
    }
    fn replicas(&self, key: &str, n: usize) -> Vec<u32> {
        let h = hash(key);
        let mut out = Vec::new();
        for (_, &node) in self.points.range(h..).chain(self.points.range(..h)) {
            if out.len() == n {
                break;
            }
            if !out.contains(&node) {
                out.push(node);
            }
        }
        out
    }
}
fn q3_cache() {
    let keys: Vec<String> = (0..20_000).map(|i| format!("user:{i}")).collect();
    let mut ring = Ring::new(0..10, 160);
    let before: Vec<Vec<u32>> = keys.iter().map(|k| ring.replicas(k, 3)).collect();
    assert!(
        before
            .iter()
            .all(|r| r.len() == 3 && r.iter().collect::<HashSet<_>>().len() == 3)
    );
    let mut load = [0usize; 10];
    before.iter().for_each(|r| load[r[0] as usize] += 1);
    let (min, max) = (*load.iter().min().unwrap(), *load.iter().max().unwrap());
    assert!(
        min > 1200 && max < 3000,
        "160 vnodes keep primaries within a factor of the 2000 mean: {load:?}"
    );
    assert!(ring.replicas("user:1", 0).is_empty());
    assert_eq!(
        ring.replicas("user:1", 99).len(),
        10,
        "only 10 distinct nodes"
    );
    ring.add(10);
    let moved: Vec<usize> = (0..keys.len())
        .filter(|&i| ring.replicas(&keys[i], 1)[0] != before[i][0])
        .collect();
    assert!(
        moved.iter().all(|&i| ring.replicas(&keys[i], 1)[0] == 10),
        "keys move ONLY to the new node"
    );
    assert!(
        moved.len() > 20_000 / 22 && moved.len() < 20_000 / 6,
        "about 1/11 moved: {}",
        moved.len()
    );
    let modulo_moved = keys.iter().filter(|k| hash(k) % 10 != hash(k) % 11).count();
    assert!(modulo_moved > 17_000);
    // one dead node: every key still has two live replicas that already hold it
    for dead in 0..11 {
        assert!(
            keys.iter().step_by(37).all(|k| ring
                .replicas(k, 3)
                .iter()
                .filter(|&&n| n != dead)
                .count()
                >= 2)
        );
    }
    println!(
        "   add 11th node: ring moved {} of 20000 primaries, modulo hashing would move {modulo_moved}",
        moved.len()
    );
}

// ---------------------------------------------------------------------------
// Q4. key-value store with a write-ahead log
// ---------------------------------------------------------------------------
/// REQUIREMENTS: put/delete/get; an acknowledged write survives a crash; recovery tolerates a half-written last record.
/// NUMBERS: 20k writes/s x 200 B = 4 MB/s ~ 350 GB/day of log without compaction. One fsync per write caps you at device sync rate;
///   GROUP COMMIT shares one fsync among all writes waiting for it.
/// API: put(k, v) returns only after the record is durable. DATA: log of [len u32][checksum u32][op u8][klen u32][key][value]; map in memory.
/// CORE: append, sync, THEN apply and acknowledge. Replay stops at the first record that is short or fails its checksum, and truncates there.
/// FAILURES: torn tail (expected); corruption in the MIDDLE (this code also stops there; a real store must alarm, not silently drop acknowledged data);
///   fsync returning an error (do not retry and carry on: the page cache state is unknown).
/// TRADE-OFFS: checkpoint/compaction bounds recovery time at the cost of extra writes.
/// REALLY TESTING: the order of durability and acknowledgement. WRONG: apply to memory, reply, then write the log.
/// FOLLOW-UP: how do you make compaction itself crash safe? (new file, sync, atomic rename, sync directory).
fn checksum(b: &[u8]) -> u32 {
    // bitwise CRC-32 (IEEE, reflected)
    !b.iter().fold(!0u32, |c, &x| {
        (0..8).fold(c ^ u32::from(x), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}
fn encode_record(key: &str, value: Option<&str>) -> Vec<u8> {
    let mut body = vec![u8::from(value.is_some())];
    body.extend((key.len() as u32).to_le_bytes());
    body.extend(key.as_bytes());
    body.extend(value.unwrap_or("").as_bytes());
    let mut rec = (body.len() as u32).to_le_bytes().to_vec();
    rec.extend(checksum(&body).to_le_bytes());
    rec.extend(body);
    rec
}
/// Returns the recovered map and the length of the valid prefix.
fn replay(log: &[u8]) -> (BTreeMap<String, String>, usize) {
    let (mut map, mut pos) = (BTreeMap::new(), 0);
    let u32_at = |p: usize| Some(u32::from_le_bytes(log.get(p..p + 4)?.try_into().ok()?));
    loop {
        let parsed = (|| {
            let len = u32_at(pos)? as usize;
            let body = log.get(pos + 8..(pos + 8).checked_add(len)?)?;
            if checksum(body) != u32_at(pos + 4)? || body.len() < 5 {
                return None;
            }
            let klen = u32::from_le_bytes(body[1..5].try_into().ok()?) as usize;
            let key = std::str::from_utf8(body.get(5..5usize.checked_add(klen)?)?).ok()?;
            let value = std::str::from_utf8(&body[5 + klen..]).ok()?;
            Some((body[0] == 1, key.to_string(), value.to_string(), 8 + len))
        })();
        let Some((is_put, key, value, used)) = parsed else {
            return (map, pos);
        };
        if is_put {
            map.insert(key, value);
        } else {
            map.remove(&key);
        }
        pos += used;
    }
}
fn q4_wal() {
    let mut r = Rng(4);
    let (mut log, mut model) = (Vec::new(), BTreeMap::new());
    let mut states = vec![(0usize, model.clone())]; // (log length, state) after each record
    for i in 0..120 {
        let key = format!("k{}", r.below(15));
        if r.below(4) == 0 {
            log.extend(encode_record(&key, None));
            model.remove(&key);
        } else {
            let v = format!("v{i}");
            log.extend(encode_record(&key, Some(&v)));
            model.insert(key, v);
        }
        states.push((log.len(), model.clone()));
    }
    // CRASH at every byte offset: recovery equals the state after the last record that fits completely
    for cut in 0..=log.len() {
        let (got, valid) = replay(&log[..cut]);
        let want = states.iter().rev().find(|(len, _)| *len <= cut).unwrap();
        assert!(got == want.1 && valid == want.0, "crash at byte {cut}");
    }
    // flip one bit anywhere: replay stops at the damaged record and never invents data
    for byte in 0..log.len() {
        let mut bad = log.clone();
        bad[byte] ^= 1 << r.below(8);
        let (got, valid) = replay(&bad);
        let want = states.iter().rev().find(|(len, _)| *len <= byte).unwrap();
        assert!(got == want.1 && valid == want.0, "bit flip in byte {byte}");
    }
    let compacted: Vec<u8> = model
        .iter()
        .flat_map(|(k, v)| encode_record(k, Some(v)))
        .collect();
    assert_eq!(replay(&compacted).0, model);
    assert_eq!(
        checksum(b"123456789"),
        0xCBF4_3926,
        "the standard CRC-32 check value"
    );
    println!(
        "   {} crash points and {} bit flips recovered correctly; compaction {} -> {} bytes",
        log.len() + 1,
        log.len(),
        log.len(),
        compacted.len()
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q3 distributed cache", q3_cache),
        ("Q4 KV store + WAL", q4_wal),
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
    fn checksum_is_crc32_ieee() {
        assert_eq!(checksum(b"123456789"), 0xCBF4_3926); // the standard check value
    }

    #[test]
    fn replay_keeps_the_valid_prefix_of_a_torn_log() {
        let mut log = encode_record("a", Some("1"));
        log.extend(encode_record("b", Some("2")));
        let before_delete = log.len();
        log.extend(encode_record("a", None));
        let (map, used) = replay(&log);
        assert_eq!(
            (map.len(), map.get("b").map(String::as_str), used),
            (1, Some("2"), log.len())
        );
        let (map, used) = replay(&log[..log.len() - 3]); // the delete was half written
        assert_eq!((map.len(), used), (2, before_delete));
    }

    #[test]
    fn replicas_are_distinct_nodes() {
        let ring = Ring::new(0..5, 50);
        for key in ["user:1", "user:2", "cart:9"] {
            let r = ring.replicas(key, 3);
            let distinct: HashSet<u32> = r.iter().copied().collect();
            assert_eq!((r.len(), distinct.len()), (3, 3));
        }
    }
}
