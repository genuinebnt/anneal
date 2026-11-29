//! RECIPE 5272 (interview): "design it, then code the core": typeahead with a cached top-k per trie prefix, and a web crawler's URL frontier with per-host politeness.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_typeahead_and_crawler
//! COMMON USES: autocomplete, crawlers.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 4 of 8 of the design questions. Before: systems_design_in_code_queues_and_notifications.rs (Q5-Q6). Next: systems_design_in_code_pubsub_and_scheduler.rs (Q9-Q10).
//!
//! TRY NEXT:
//!   - [M] In Q7 support DECREASING a count (a deleted query). Why does the cached top-k stop being enough, and what must a node remember or recompute?
//!
//! QUESTION BANK
//! Q7. Design typeahead: a trie with top-k per prefix. [Medium] [asked: very common]
//! Q8. Design a web crawler's URL frontier with politeness. [Medium] [asked: common]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};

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
// Q7. typeahead
// ---------------------------------------------------------------------------
/// REQUIREMENTS: for a prefix return the k most frequent queries, p99 under 20 ms per keystroke; counts may lag by minutes.
/// NUMBERS: 10 M distinct queries x ~20 chars ~ up to 2e8 trie nodes uncompressed -> compress paths, cap depth, shard by prefix.
///   5 B searches/day x ~10 keystrokes = 600k lookups/s: precompute, cache at the edge.
/// API: suggest(prefix) -> [query]. DATA: trie; each node caches its top k as (count, query).
/// CORE: reads walk the prefix and return the cache. When one count RISES, only that query can move up, so re-ranking it in each
///   ancestor's list is exact. (Falling counts break this: see TRY NEXT.)
/// FAILURES: offensive suggestions (filter list applied at serve time); stale index (build offline, swap atomically).
/// TRADE-OFFS: O(len x k) writes for O(len) reads.
/// REALLY TESTING: moving work to write time. WRONG: DFS of the whole subtree on every keystroke.
/// FOLLOW-UP: typo tolerance, personalisation, time-decayed counts.
#[derive(Default)]
struct TrieNode {
    children: BTreeMap<u8, TrieNode>,
    top: Vec<(Reverse<u64>, String)>,
}
struct Typeahead {
    root: TrieNode,
    counts: HashMap<String, u64>,
    k: usize,
}
impl Typeahead {
    fn record(&mut self, q: &str, times: u64) {
        let total = *self
            .counts
            .entry(q.to_string())
            .and_modify(|c| *c += times)
            .or_insert(times);
        let k = self.k;
        let update = |n: &mut TrieNode| {
            n.top.retain(|(_, s)| s != q);
            let item = (Reverse(total), q.to_string());
            let at = n.top.binary_search(&item).unwrap_err();
            n.top.insert(at, item);
            n.top.truncate(k);
        };
        let mut node = &mut self.root;
        update(node);
        for b in q.bytes() {
            node = node.children.entry(b).or_default();
            update(node);
        }
    }
    fn suggest(&self, prefix: &str) -> Vec<&str> {
        prefix
            .bytes()
            .try_fold(&self.root, |n, b| n.children.get(&b))
            .map_or_else(Vec::new, |n| {
                n.top.iter().map(|(_, s)| s.as_str()).collect()
            })
    }
}
fn q7_typeahead() {
    let mut r = Rng(7);
    let mut t = Typeahead {
        root: TrieNode::default(),
        counts: HashMap::new(),
        k: 4,
    };
    let word = |r: &mut Rng, max: u64| {
        (0..1 + r.below(max))
            .map(|_| char::from(b'a' + r.below(4) as u8))
            .collect::<String>()
    };
    for step in 0..4000 {
        let q = word(&mut r, 6);
        t.record(&q, 1 + r.below(5));
        if step % 10 == 0 {
            let prefix = if r.below(5) == 0 {
                String::new()
            } else {
                word(&mut r, 3)
            };
            let mut want: Vec<(Reverse<u64>, &str)> = t
                .counts
                .iter()
                .filter(|(q, _)| q.starts_with(&prefix))
                .map(|(q, &c)| (Reverse(c), q.as_str()))
                .collect();
            want.sort_unstable();
            assert_eq!(
                t.suggest(&prefix),
                want.iter().take(4).map(|x| x.1).collect::<Vec<_>>(),
                "prefix {prefix:?}"
            );
        }
    }
    println!(
        "   {} distinct queries: cached top-4 equals a brute-force scan at 400 checkpoints",
        t.counts.len()
    );
}

// ---------------------------------------------------------------------------
// Q8. crawler frontier
// ---------------------------------------------------------------------------
/// REQUIREMENTS: fetch each URL once, never hit one host more than once per delay or twice at the same time, use many workers.
/// NUMBERS: 1 B pages/month ~ 400 pages/s; at 100 KB each ~ 40 MB/s; politeness of 1 s/host means 400+ hosts must be active at once.
/// API: add(url); next(now) -> url?; done(host, now). DATA: per-host FIFO; heap of (earliest allowed time, host); seen-set (Bloom + store).
/// CORE: a host is in the heap only when it has work and no request in flight. `done` re-arms it at now + delay.
/// FAILURES: spider traps (cap depth and per-host URLs); a worker dies (lease the host, re-arm on expiry); robots.txt changes.
/// TRADE-OFFS: a Bloom filter seen-set saves memory but false positives skip pages for ever.
/// REALLY TESTING: scheduling by next-eligible time. WRONG: one global FIFO plus sleep().
/// FOLLOW-UP: priority (freshness, rank) inside politeness; URL canonicalisation before dedupe.
#[derive(Default)]
struct Frontier {
    seen: HashSet<(String, String)>,
    queues: HashMap<String, VecDeque<String>>,
    ready: BinaryHeap<Reverse<(u64, String)>>,
    busy: HashSet<String>,
    next_ok: HashMap<String, u64>,
}
impl Frontier {
    const DELAY: u64 = 20;
    fn add(&mut self, host: &str, path: &str) -> bool {
        if !self.seen.insert((host.into(), path.into())) {
            return false;
        }
        let q = self.queues.entry(host.into()).or_default();
        q.push_back(path.into());
        if q.len() == 1 && !self.busy.contains(host) {
            self.ready.push(Reverse((
                *self.next_ok.get(host).unwrap_or(&0),
                host.into(),
            )));
        }
        true
    }
    fn next(&mut self, now: u64) -> Option<(String, String)> {
        if self.ready.peek()?.0.0 > now {
            return None;
        }
        let Reverse((_, host)) = self.ready.pop()?;
        let path = self.queues.get_mut(&host)?.pop_front()?;
        self.busy.insert(host.clone());
        Some((host, path))
    }
    fn done(&mut self, host: &str, now: u64) {
        assert!(self.busy.remove(host));
        self.next_ok.insert(host.into(), now + Self::DELAY);
        if !self.queues[host].is_empty() {
            self.ready.push(Reverse((now + Self::DELAY, host.into())));
        }
    }
}
fn q8_frontier() {
    let mut r = Rng(8);
    let mut f = Frontier::default();
    let mut expected = HashSet::new();
    let add_random = |f: &mut Frontier, r: &mut Rng, expected: &mut HashSet<(String, String)>| {
        let (h, p) = (format!("h{}", r.below(12)), format!("/{}", r.below(60)));
        assert_eq!(
            f.add(&h, &p),
            expected.insert((h, p)),
            "dedupe agrees with a set"
        );
    };
    (0..150).for_each(|_| add_random(&mut f, &mut r, &mut expected));
    let (mut now, mut fetched, mut in_flight, mut finished_at) = (
        0u64,
        HashSet::new(),
        Vec::<(u64, String)>::new(),
        HashMap::<String, u64>::new(),
    );
    let mut discoveries = 400;
    while fetched.len() < expected.len() || !in_flight.is_empty() {
        now += 1;
        in_flight.retain(|(end, host)| {
            if *end > now {
                return true;
            }
            f.done(host, now);
            finished_at.insert(host.clone(), now);
            false
        });
        while in_flight.len() < 5 {
            let Some((h, p)) = f.next(now) else { break };
            assert!(
                !in_flight.iter().any(|(_, x)| *x == h),
                "one request per host at a time"
            );
            assert!(
                finished_at
                    .get(&h)
                    .is_none_or(|&t| now >= t + Frontier::DELAY),
                "politeness delay for {h}"
            );
            assert!(fetched.insert((h.clone(), p)), "each URL once");
            in_flight.push((now + 1 + r.below(8), h));
            if discoveries > 0 {
                discoveries -= 1;
                add_random(&mut f, &mut r, &mut expected);
            }
        }
        assert!(now < 100_000, "the frontier made no progress");
    }
    assert_eq!(fetched, expected);
    println!(
        "   {} distinct URLs on 12 hosts fetched once each by 5 workers in {now} ticks, politeness never violated",
        fetched.len()
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q7 typeahead", q7_typeahead),
        ("Q8 crawler frontier", q8_frontier),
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
    fn suggestions_are_the_top_k_by_count_and_follow_updates() {
        let mut t = Typeahead {
            root: TrieNode::default(),
            counts: HashMap::new(),
            k: 2,
        };
        t.record("rust", 3);
        t.record("ruby", 5);
        t.record("rug", 1);
        assert_eq!(t.suggest("ru"), ["ruby", "rust"]);
        t.record("rug", 10);
        assert_eq!(t.suggest("ru"), ["rug", "ruby"]);
        assert!(t.suggest("x").is_empty());
    }

    #[test]
    fn a_host_is_fetched_once_at_a_time_and_waits_for_its_delay() {
        let mut f = Frontier::default();
        assert!(f.add("a", "/1") && f.add("a", "/2"));
        assert!(!f.add("a", "/1"), "seen before");
        assert_eq!(f.next(0), Some(("a".into(), "/1".into())));
        assert_eq!(f.next(0), None, "the host is busy");
        f.done("a", 5);
        assert_eq!(f.next(5 + Frontier::DELAY - 1), None, "too soon");
        assert_eq!(f.next(5 + Frontier::DELAY), Some(("a".into(), "/2".into())));
    }
}
