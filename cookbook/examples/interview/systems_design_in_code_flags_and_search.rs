//! RECIPE 5276 (interview): "design it, then code the core": a feature-flag service with stable percentage ramps, and a search index with boolean, phrase and ranked queries.
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code_flags_and_search
//! COMMON USES: feature flags, search.
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 8 of 8 of the design questions. Before: systems_design_in_code_streams_and_logs.rs (Q13-Q14).
//!
//! QUESTION BANK
//! Q15. Design a feature-flag service. [Medium] [asked: common]
//! Q16. Design a search index: boolean, phrase and ranked queries. [Hard] [asked: common]

use std::collections::{BTreeMap, HashMap, HashSet};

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
// Q15. feature flags
// ---------------------------------------------------------------------------
/// REQUIREMENTS: evaluate locally in microseconds; same user keeps the same answer; ramp 1% -> 100%; kill switch propagates in seconds.
/// NUMBERS: 500 flags x 1 KB = 500 KB snapshot per SDK; 1 M evaluations/s cannot be remote calls: push or poll snapshots.
/// API: is_on(flag, user) -> bool. DATA: snapshot(version, flags{ enabled, allow list, percent in basis points }).
/// CORE: bucket = hash(flag, user) mod 10000; on iff bucket < basis_points. Raising the percentage only ADDS users. Including the
///   flag name makes different flags choose different users. SDKs ignore snapshots older than the one they hold.
/// FAILURES: control plane down (serve the last snapshot; ship a default in code); stale SDKs disagree for a while.
/// TRADE-OFFS: local evaluation exposes rules to the client; evaluate server side for secrets.
/// REALLY TESTING: sticky, monotonic bucketing. WRONG: random() per request.
/// FOLLOW-UP: flag debt (expiry and owners), audit log, experiment exposure logging.
#[derive(Clone, Default)]
struct Flag {
    killed: bool,
    allow: HashSet<u64>,
    basis_points: u64,
}
#[derive(Default)]
struct Flags {
    version: u64,
    flags: HashMap<String, Flag>,
}
impl Flags {
    fn apply(&mut self, version: u64, flags: HashMap<String, Flag>) -> bool {
        let newer = version > self.version;
        if newer {
            (self.version, self.flags) = (version, flags);
        }
        newer
    }
    fn is_on(&self, name: &str, user: u64) -> bool {
        self.flags.get(name).is_some_and(|f| {
            !f.killed
                && (f.allow.contains(&user)
                    || hash(&format!("{name}:{user}")) % 10_000 < f.basis_points)
        })
    }
}
fn q15_flags() {
    let snapshot = |bp: u64, killed: bool| {
        let f = Flag {
            killed,
            allow: HashSet::from([7]),
            basis_points: bp,
        };
        HashMap::from([
            ("new-ui".to_string(), f.clone()),
            ("new-api".to_string(), f),
        ])
    };
    let mut sdk = Flags::default();
    let mut previous = HashSet::new();
    for (v, bp) in [(1, 0), (2, 100), (3, 1000), (4, 5000), (5, 10_000)] {
        assert!(sdk.apply(v, snapshot(bp, false)));
        let on: HashSet<u64> = (0..50_000).filter(|&u| sdk.is_on("new-ui", u)).collect();
        assert!(previous.is_subset(&on), "ramping up never removes a user");
        assert!(on.contains(&7));
        let share = on.len() as f64 / 50_000.0;
        assert!(
            (share - bp as f64 / 10_000.0).abs() < 0.01,
            "{bp} bp gave {share}"
        );
        previous = on;
    }
    sdk.apply(6, snapshot(1000, false));
    let ui: HashSet<u64> = (0..50_000).filter(|&u| sdk.is_on("new-ui", u)).collect();
    let both = ui.iter().filter(|&&u| sdk.is_on("new-api", u)).count() as f64 / ui.len() as f64;
    assert!(
        both < 0.2,
        "two 10% flags overlap on ~10% of each other's users, not 100%: {both}"
    );
    sdk.apply(7, snapshot(10_000, true));
    assert!(
        !sdk.is_on("new-ui", 7),
        "the kill switch beats the allow list"
    );
    assert!(
        !sdk.apply(6, snapshot(10_000, false)),
        "a delayed older snapshot is ignored"
    );
    assert!(!sdk.is_on("new-ui", 1) && !sdk.is_on("unknown", 1));
    println!(
        "   ramp 0 -> 100% was monotonic; overlap of two independent 10% flags: {:.1}%",
        both * 100.0
    );
}

// ---------------------------------------------------------------------------
// Q16. search index
// ---------------------------------------------------------------------------
/// REQUIREMENTS: AND queries, exact phrases, ranked top-k, document deletion.
/// NUMBERS: 100 M docs x 500 tokens = 5e10 postings; at ~2 bytes each compressed ~ 100 GB + positions -> shard by document.
/// API: add(doc); delete(id); search(terms). DATA: term -> postings sorted by doc id, each with positions; doc lengths; tombstones.
/// CORE: ids only grow, so postings stay sorted by appending. AND intersects from the RAREST term. A phrase needs positions
///   p, p+1, ... in the same document. BM25 scores by rarity (idf) and saturating term frequency normalised by length.
/// FAILURES: a shard is slow (deadline, return partial results and say so); deletes pile up (merge segments to drop tombstones).
/// TRADE-OFFS: document sharding queries every shard but indexes simply; term sharding is the opposite.
/// REALLY TESTING: the inverted index and intersection cost. WRONG: LIKE '%term%'.
/// FOLLOW-UP: compression (delta + varint), skip pointers, near-real-time segments.
#[derive(Default)]
struct Index {
    postings: HashMap<String, Vec<(usize, Vec<u32>)>>,
    docs: Vec<Vec<String>>,
    deleted: HashSet<usize>,
}
impl Index {
    fn add(&mut self, text: &str) {
        let id = self.docs.len();
        let tokens: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        for (pos, t) in tokens.iter().enumerate() {
            let list = self.postings.entry(t.clone()).or_default();
            if list.last().is_none_or(|p| p.0 != id) {
                list.push((id, vec![]));
            }
            list.last_mut().unwrap().1.push(pos as u32);
        }
        self.docs.push(tokens);
    }
    fn positions(&self, term: &str, doc: usize) -> Option<&[u32]> {
        let list = self.postings.get(term)?;
        list.binary_search_by_key(&doc, |p| p.0)
            .ok()
            .map(|i| list[i].1.as_slice())
    }
    fn and(&self, terms: &[&str]) -> Vec<usize> {
        let Some(rarest) = terms
            .iter()
            .min_by_key(|t| self.postings.get(**t).map_or(0, Vec::len))
        else {
            return vec![];
        };
        let candidates = self
            .postings
            .get(*rarest)
            .into_iter()
            .flatten()
            .map(|p| p.0);
        candidates
            .filter(|&d| {
                !self.deleted.contains(&d) && terms.iter().all(|t| self.positions(t, d).is_some())
            })
            .collect()
    }
    fn phrase(&self, terms: &[&str]) -> Vec<usize> {
        let mut docs = self.and(terms);
        docs.retain(|&d| {
            self.positions(terms[0], d).unwrap().iter().any(|&start| {
                terms.iter().enumerate().all(|(i, t)| {
                    self.positions(t, d)
                        .unwrap()
                        .binary_search(&(start + i as u32))
                        .is_ok()
                })
            })
        });
        docs
    }
    /// BM25 (k1 = 1.2, b = 0.75) over live documents containing any query term.
    fn ranked(&self, terms: &[&str], k: usize) -> Vec<(usize, f64)> {
        let live = (self.docs.len() - self.deleted.len()) as f64;
        let total_len: usize = (0..self.docs.len())
            .filter(|d| !self.deleted.contains(d))
            .map(|d| self.docs[d].len())
            .sum();
        let average = total_len as f64 / live.max(1.0);
        let mut score = BTreeMap::<usize, f64>::new();
        for t in terms {
            let list: Vec<_> = self
                .postings
                .get(*t)
                .into_iter()
                .flatten()
                .filter(|p| !self.deleted.contains(&p.0))
                .collect();
            let idf = (1.0 + (live - list.len() as f64 + 0.5) / (list.len() as f64 + 0.5)).ln();
            for (d, pos) in list {
                let tf = pos.len() as f64;
                *score.entry(*d).or_default() += idf * tf * 2.2
                    / (tf + 1.2 * (0.25 + 0.75 * self.docs[*d].len() as f64 / average));
            }
        }
        let mut out: Vec<_> = score.into_iter().collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        out.truncate(k);
        out
    }
}
fn q16_search() {
    let mut r = Rng(16);
    let vocab = [
        "the", "rust", "queue", "lock", "log", "cache", "ring", "lease",
    ];
    let mut ix = Index::default();
    for _ in 0..600 {
        let n = 2 + r.below(14);
        let text: Vec<&str> = (0..n)
            .map(|_| {
                let rare_to_common = 1 + r.below(8); // skewed: early words are more frequent
                vocab[r.below(rare_to_common) as usize]
            })
            .collect();
        ix.add(&text.join(" "));
    }
    for _ in 0..100 {
        ix.deleted.insert(r.below(600) as usize);
    }
    let mut phrase_hits = 0;
    for _ in 0..400 {
        let terms: Vec<&str> = (0..1 + r.below(3))
            .map(|_| vocab[r.below(8) as usize])
            .collect();
        let live = || (0..ix.docs.len()).filter(|d| !ix.deleted.contains(d));
        let want_and: Vec<usize> = live()
            .filter(|&d| terms.iter().all(|t| ix.docs[d].iter().any(|x| x == t)))
            .collect();
        assert_eq!(ix.and(&terms), want_and);
        let want_phrase: Vec<usize> = live()
            .filter(|&d| {
                ix.docs[d]
                    .windows(terms.len())
                    .any(|w| w.iter().map(String::as_str).eq(terms.iter().copied()))
            })
            .collect();
        assert_eq!(ix.phrase(&terms), want_phrase, "phrase {terms:?}");
        phrase_hits += want_phrase.len();
    }
    assert!(phrase_hits > 0);
    let mut small = Index::default();
    [
        "lease lease cache",
        "lease cache cache cache cache cache cache",
        "cache log",
        "cache queue",
    ]
    .iter()
    .for_each(|d| small.add(d));
    let top = small.ranked(&["lease", "cache"], 4);
    assert_eq!(
        top[0].0, 0,
        "the short document with the rare term twice ranks first: {top:?}"
    );
    assert!(top.windows(2).all(|w| w[0].1 >= w[1].1) && top.len() == 4);
    assert!(small.ranked(&["absent"], 3).is_empty() && small.and(&[]).is_empty());
    println!(
        "   400 random AND and phrase queries matched a full scan ({phrase_hits} phrase hits); BM25 ordering checked"
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q15 feature flags", q15_flags),
        ("Q16 search index", q16_search),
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
    fn ramps_are_sticky_and_monotonic_and_old_snapshots_are_ignored() {
        let flag = |bp| Flag {
            basis_points: bp,
            ..Flag::default()
        };
        let mut f = Flags::default();
        assert!(f.apply(2, HashMap::from([("new_ui".to_string(), flag(1_000))])));
        let at_10: Vec<u64> = (0..2_000).filter(|&u| f.is_on("new_ui", u)).collect();
        assert!(!f.apply(1, HashMap::new()), "an older snapshot never wins");
        assert!(f.apply(3, HashMap::from([("new_ui".to_string(), flag(2_000))])));
        assert!(
            at_10.iter().all(|&u| f.is_on("new_ui", u)),
            "nobody loses the flag on a ramp up"
        );
        let killed = Flag {
            killed: true,
            allow: HashSet::from([7]),
            basis_points: 10_000,
        };
        assert!(f.apply(4, HashMap::from([("new_ui".to_string(), killed)])));
        assert!(
            !f.is_on("new_ui", 7),
            "the kill switch beats the allow list"
        );
    }

    #[test]
    fn and_phrase_and_deletes_on_a_tiny_index() {
        let mut ix = Index::default();
        for d in ["the quick brown fox", "the lazy dog", "quick fox jumps"] {
            ix.add(d);
        }
        assert_eq!(ix.and(&["quick", "fox"]), [0, 2]);
        assert_eq!(
            ix.phrase(&["quick", "fox"]),
            [2],
            "only doc 2 has them side by side"
        );
        assert_eq!(ix.ranked(&["dog"], 1)[0].0, 1);
        ix.deleted.insert(2);
        assert_eq!(ix.and(&["quick", "fox"]), [0]);
    }
}
