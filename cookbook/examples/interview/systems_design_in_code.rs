//! RECIPE 651 (interview): "design it, then code the core": a URL shortener (ids, base62, collisions) and a rate limiter (fixed window, sliding log, sliding counter, token bucket, GCRA).
//! LEVEL: advanced
//! Use in: system-design and "design + code" interview rounds; sketching the core data structure before writing a design doc.   Run: cargo run --release --example systems_design_in_code
//! COMMON USES: URL shorteners, API gateways (rate limits).
#![allow(dead_code)]
//!
//! HOW TO USE A QUESTION: read only the question and REQUIREMENTS, say your NUMBERS and API aloud, design the core, then read the code.
//! Every core runs on a VIRTUAL CLOCK (`now: u64`) and a seeded RNG, so each run is identical. The capacity numbers are assumed
//! workloads chosen for practice, not measurements of any real service. "Disk", "network" and "node" are in-memory stand-ins.
//!
//! Read: https://sre.google/sre-book/table-of-contents/ (overload, leases, queues) and https://aws.amazon.com/builders-library/
//! Read: Kleppmann, "Designing Data-Intensive Applications" (title only, not re-read here).
//! Part 1 of 8 of the design questions. Next: systems_design_in_code_cache_and_wal.rs (Q3-Q4).
//!
//! TRY NEXT:
//!   - [S] In Q2 change the sliding-window COUNTER's weighting to ignore the previous window. Predict the worst admitted count inside one window, then print it.
//!
//! QUESTION BANK
//! Q1. Design a URL shortener; code id generation, base62 and collision handling. [Medium] [asked: very common]
//! Q2. Design a rate limiter; compare fixed window, sliding log, sliding counter, token bucket and GCRA. [Medium] [asked: very common]

use std::collections::{HashMap, HashSet, VecDeque};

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
// Q1. URL shortener
// ---------------------------------------------------------------------------
/// REQUIREMENTS: create a short code for a long URL (optional custom alias); redirect by code; codes are unique and not trivially enumerable.
/// NUMBERS: 100 M new links/month ~ 40 writes/s (peak 400); 100:1 reads ~ 4k/s (peak 40k). 5 years = 6e9 rows x ~500 B = 3 TB.
///   62^7 = 3.5e12 codes, so 7 characters leave ~580x headroom.
/// API: POST /links {url, alias?} -> {code}; GET /{code} -> 301 (cacheable) or 302 (if you must count every click).
/// DATA: links(code PK, url, owner, created_at, expires_at). Shard by hash(code): every read has the code.
/// CORE: ids come from a counter (each app server leases a BLOCK of ids, so no per-write coordination), then pass through a BIJECTION on
///   [0, 62^7): unique because it is invertible, and neighbours do not look sequential. This is obfuscation, NOT secrecy.
///   The alternative, hash(url) truncated, needs a read-before-write and a probe on collision (also coded).
/// FAILURES: a server dies holding a block (the ids are wasted, which is fine); hot link (CDN + cache); alias race (unique constraint).
/// TRADE-OFFS: 301 saves load but loses analytics and cannot be revoked in browser caches.
/// REALLY TESTING: uniqueness without a global lock. WRONG: "random 7 chars never collide" (birthday bound: some collision becomes likely after ~2 M links, about sqrt(3.5e12)).
/// FOLLOW-UP: custom aliases share the namespace: how do you stop an alias from squatting a future generated code?
const CODE_SPACE: u64 = 62u64.pow(7);
const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const MULT: u64 = 1_580_030_173; // odd and not a multiple of 31, hence coprime with 62^7
fn mod_inverse(a: u64, m: u64) -> u64 {
    let (mut old_r, mut r, mut old_s, mut s) = (a as i128, m as i128, 1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    assert_eq!(old_r, 1, "not coprime");
    old_s.rem_euclid(m as i128) as u64
}
fn mulmod(a: u64, b: u64) -> u64 {
    (u128::from(a) * u128::from(b) % u128::from(CODE_SPACE)) as u64
}
fn base62(mut n: u64) -> String {
    let mut out = [b'0'; 7];
    for slot in out.iter_mut().rev() {
        *slot = ALPHABET[(n % 62) as usize];
        n /= 62;
    }
    String::from_utf8(out.to_vec()).unwrap()
}
fn unbase62(s: &str) -> Option<u64> {
    if s.len() != 7 {
        return None;
    }
    s.bytes().try_fold(0u64, |n, b| {
        Some(n * 62 + ALPHABET.iter().position(|&a| a == b)? as u64)
    })
}
#[derive(Default)]
struct Shortener {
    links: HashMap<String, String>,
    next_id: u64,
}
impl Shortener {
    fn create(&mut self, url: &str, alias: Option<&str>) -> Result<String, &'static str> {
        if let Some(a) = alias {
            // aliases must not be exactly 7 chars: that keeps them out of the generated namespace for ever
            if a.is_empty() {
                return Err("alias is empty");
            }
            if a.len() == 7 {
                return Err("alias length 7 is reserved");
            }
            if self.links.contains_key(a) {
                return Err("alias taken");
            }
            self.links.insert(a.to_string(), url.to_string());
            return Ok(a.to_string());
        }
        let code = base62(mulmod(self.next_id, MULT));
        self.next_id += 1;
        let previous = self.links.insert(code.clone(), url.to_string());
        assert!(previous.is_none(), "a bijection cannot collide");
        Ok(code)
    }
}
/// Content-addressed variant: truncate a hash, probe with a salt on collision. Same URL gives the same code.
fn hashed_code(table: &mut HashMap<u64, String>, url: &str, space: u64) -> (u64, u32) {
    for probe in 0u32.. {
        let code = hash(&format!("{url}#{probe}")) % space;
        match table.get(&code) {
            Some(u) if u != url => continue,
            _ => {
                table.insert(code, url.to_string());
                return (code, probe);
            }
        }
    }
    unreachable!()
}
fn q1_url_shortener() {
    let inv = mod_inverse(MULT, CODE_SPACE);
    let mut s = Shortener::default();
    let mut seen = HashSet::new();
    for id in 0..50_000u64 {
        let code = s
            .create(&format!("https://example.com/{id}"), None)
            .unwrap();
        assert_eq!(
            mulmod(unbase62(&code).unwrap(), inv),
            id,
            "the code decodes back to the id"
        );
        assert!(seen.insert(code));
    }
    for edge in [0, 1, 61, 62, CODE_SPACE - 1] {
        assert_eq!(unbase62(&base62(edge)), Some(edge));
    }
    assert_eq!(unbase62("!!!!!!!"), None);
    assert!(s.create("u", Some("docs")).is_ok());
    assert_eq!(s.create("v", Some("docs")), Err("alias taken"));
    assert_eq!(
        s.create("v", Some("abcdefg")),
        Err("alias length 7 is reserved")
    );
    assert_eq!(s.create("v", Some("")), Err("alias is empty"));
    // a deliberately tiny space forces collisions in the hashed variant
    let (mut table, mut probes, mut codes) = (HashMap::new(), 0, HashMap::new());
    for i in 0..900 {
        let url = format!("u{i}");
        let (c, p) = hashed_code(&mut table, &url, 1000);
        probes += p;
        codes.insert(url, c);
    }
    assert!(
        probes > 0 && table.len() == 900,
        "collisions happened and every URL still got its own code"
    );
    assert!(
        codes
            .iter()
            .all(|(u, &c)| hashed_code(&mut table, u, 1000).0 == c),
        "idempotent per URL"
    );
    println!(
        "   50000 unique codes; hashed variant at 90% load needed {probes} extra probes for 900 URLs"
    );
}

// ---------------------------------------------------------------------------
// Q2. rate limiter
// ---------------------------------------------------------------------------
/// REQUIREMENTS: per-key limit "L requests per window W" with optional burst; decide in under 1 ms; state shared by many gateways.
/// NUMBERS: 1 M active keys x ~50 B = 50 MB (counter/GCRA) versus 1 M x L=1000 x 8 B = 8 GB for a sliding LOG.
/// API: allow(key, now) -> bool (plus Retry-After). DATA: key -> small state, with TTL; atomic update (Redis script or owner shard).
/// CORE: fixed window is cheap but admits 2L around a boundary; the log is exact but big; the weighted counter approximates it;
///   token bucket and GCRA are the SAME policy while time does not go back: GCRA stores one timestamp (the theoretical arrival
///   time) instead of a level. On a time that went back, none of these four grants new allowance (GCRA gets stricter).
/// FAILURES: limiter store down (fail open or closed? decide per endpoint); clock skew between gateways (use the store's clock).
/// TRADE-OFFS: a local limit of L/N per gateway needs no shared store but is wrong under uneven balancing.
/// REALLY TESTING: boundary behaviour and memory per key. WRONG: read-then-write without atomicity.
/// FOLLOW-UP: weighted requests; a hierarchy of limits (user inside tenant inside global).
struct FixedWindow {
    limit: u32,
    window: u64,
    cur: u64,
    count: u32,
}
impl FixedWindow {
    fn allow(&mut self, now: u64) -> bool {
        if now / self.window > self.cur {
            // only FORWARD: a gateway with a slow clock must not reopen an old window
            (self.cur, self.count) = (now / self.window, 0);
        }
        let ok = self.count < self.limit;
        self.count += u32::from(ok);
        ok
    }
}
struct SlidingLog {
    limit: usize,
    window: u64,
    log: VecDeque<u64>,
}
impl SlidingLog {
    fn allow(&mut self, now: u64) -> bool {
        while self.log.front().is_some_and(|&t| t + self.window <= now) {
            self.log.pop_front();
        }
        let ok = self.log.len() < self.limit;
        if ok {
            self.log.push_back(now);
        }
        ok
    }
}
struct SlidingCounter {
    limit: u64,
    window: u64,
    cur: u64,
    count: u64,
    prev: u64,
}
impl SlidingCounter {
    fn allow(&mut self, now: u64) -> bool {
        let now = now.max(self.cur * self.window); // a clock that stepped back must not reopen an old window
        let w = now / self.window;
        if w != self.cur {
            self.prev = if w == self.cur + 1 { self.count } else { 0 };
            (self.cur, self.count) = (w, 0);
        }
        // estimate = prev * (fraction of the previous window still inside the sliding window) + count, in integers
        let weighted = self.prev * (self.window - now % self.window) + self.count * self.window;
        let ok = weighted + self.window <= self.limit * self.window;
        self.count += u64::from(ok);
        ok
    }
}
/// Level measured in milliseconds of credit: one token = `every` ms, so the arithmetic is exact.
struct TokenBucket {
    burst: u64,
    every: u64,
    level: u64,
    last: u64,
}
impl TokenBucket {
    fn new(burst: u64, every: u64) -> Self {
        TokenBucket {
            burst,
            every,
            level: burst * every,
            last: 0,
        }
    }
    fn allow(&mut self, now: u64) -> bool {
        let elapsed = now.saturating_sub(self.last); // an earlier `now` earns nothing (plain `-` wraps in release)
        self.level = self
            .level
            .saturating_add(elapsed)
            .min(self.burst * self.every);
        self.last = self.last.max(now);
        let ok = self.level >= self.every;
        if ok {
            self.level -= self.every;
        }
        ok
    }
}
struct Gcra {
    burst: u64,
    every: u64,
    tat: u64,
}
impl Gcra {
    fn allow(&mut self, now: u64) -> bool {
        let ok = self.burst > 0 && self.tat.saturating_sub(now) <= (self.burst - 1) * self.every;
        if ok {
            self.tat = self.tat.max(now) + self.every;
        }
        ok
    }
}
/// The most admissions found in any half-open interval of length `window`.
fn worst_in_window(admitted: &[u64], window: u64) -> usize {
    admitted
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            admitted[i..]
                .iter()
                .take_while(|&&t| t < s + window)
                .count()
        })
        .max()
        .unwrap_or(0)
}
fn q2_rate_limiter() {
    // a time that goes back (another gateway's clock) must not buy more admissions
    const SKEWED: [u64; 6] = [500, 500, 399, 399, 500, 500];
    let mut f = FixedWindow {
        limit: 2,
        window: 100,
        cur: 0,
        count: 0,
    };
    assert_eq!(SKEWED.iter().filter(|&&t| f.allow(t)).count(), 2, "fixed");
    let mut c = SlidingCounter {
        limit: 2,
        window: 100,
        cur: 0,
        count: 0,
        prev: 0,
    };
    assert_eq!(SKEWED.iter().filter(|&&t| c.allow(t)).count(), 2, "counter");
    let mut b = TokenBucket::new(2, 1000);
    assert_eq!(SKEWED.iter().filter(|&&t| b.allow(t)).count(), 2, "bucket");
    assert!(
        !b.allow(0) && !b.allow(1000),
        "no credit for the same span twice"
    );
    let mut none = Gcra {
        burst: 0,
        every: 100,
        tat: 0,
    };
    assert!(
        !none.allow(0) && !TokenBucket::new(0, 100).allow(0),
        "burst 0"
    );
    let mut fixed = FixedWindow {
        limit: 10,
        window: 1000,
        cur: 0,
        count: 0,
    };
    let boundary: Vec<u64> = [999; 10]
        .into_iter()
        .chain([1000; 10])
        .filter(|&t| fixed.allow(t))
        .collect();
    assert_eq!(boundary.len(), 20, "fixed window admits 2L within 2 ms");
    let mut r = Rng(2);
    let mut worst_counter = 0;
    for _ in 0..200 {
        let mut log = SlidingLog {
            limit: 10,
            window: 1000,
            log: VecDeque::new(),
        };
        let mut counter = SlidingCounter {
            limit: 10,
            window: 1000,
            cur: 0,
            count: 0,
            prev: 0,
        };
        let (mut tb, mut gcra) = (
            TokenBucket::new(5, 100),
            Gcra {
                burst: 5,
                every: 100,
                tat: 0,
            },
        );
        let (mut now, mut by_log, mut by_counter, mut by_tb, mut all) =
            (0, vec![], vec![], vec![], vec![]);
        for _ in 0..600 {
            now += if r.below(10) == 0 {
                r.below(900)
            } else {
                r.below(30)
            };
            // oracle for the log: count earlier admissions inside (now - W, now]
            let inside = by_log.iter().filter(|&&t: &&u64| t + 1000 > now).count();
            let ok = log.allow(now);
            assert_eq!(ok, inside < 10);
            if ok {
                by_log.push(now);
            }
            if counter.allow(now) {
                by_counter.push(now);
            }
            let a = tb.allow(now);
            assert_eq!(
                a,
                gcra.allow(now),
                "token bucket and GCRA are the same policy (t={now})"
            );
            if a {
                by_tb.push(now);
            }
            all.push(now);
        }
        assert!(worst_in_window(&by_log, 1000) <= 10);
        worst_counter = worst_counter.max(worst_in_window(&by_counter, 1000));
        // token bucket bound: any interval of length d admits at most burst + d/every
        assert!(worst_in_window(&by_tb, 1000) <= 5 + 10);
    }
    assert!(
        worst_counter > 10 && worst_counter <= 20,
        "the weighted counter is an approximation: worst {worst_counter}"
    );
    println!(
        "   limit 10/s: fixed window admitted 20 at a boundary; sliding counter worst {worst_counter}; sliding log never above 10"
    );
}

fn main() {
    let questions: [(&str, fn()); 2] = [
        ("Q1 URL shortener", q1_url_shortener),
        ("Q2 rate limiter", q2_rate_limiter),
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
    fn base62_codes_are_seven_chars_and_round_trip() {
        assert_eq!(base62(0), "0000000");
        assert_eq!(base62(61), "000000z");
        for n in [1, 62, 3_843, CODE_SPACE - 1] {
            assert_eq!(unbase62(&base62(n)), Some(n));
        }
        assert_eq!(unbase62("abc"), None, "wrong length");
        assert_eq!(unbase62("000000!"), None, "not in the alphabet");
    }

    #[test]
    fn aliases_stay_out_of_the_generated_namespace() {
        let mut s = Shortener::default();
        assert_eq!(
            s.create("https://a.example", Some("home")),
            Ok("home".to_string())
        );
        assert_eq!(
            s.create("https://b.example", Some("home")),
            Err("alias taken")
        );
        assert_eq!(
            s.create("https://b.example", Some("sevench")),
            Err("alias length 7 is reserved")
        );
        let (a, b) = (s.create("x", None).unwrap(), s.create("y", None).unwrap());
        assert!(a.len() == 7 && b.len() == 7 && a != b);
    }

    #[test]
    fn limiters_admit_the_limit_then_reopen() {
        let mut fw = FixedWindow {
            limit: 2,
            window: 10,
            cur: 0,
            count: 0,
        };
        assert_eq!(
            [0, 1, 2, 10].map(|t| fw.allow(t)),
            [true, true, false, true]
        );
        let mut log = SlidingLog {
            limit: 2,
            window: 10,
            log: VecDeque::new(),
        };
        assert_eq!(
            [0, 1, 9, 10].map(|t| log.allow(t)),
            [true, true, false, true]
        );
        let mut g = Gcra {
            burst: 2,
            every: 5,
            tat: 0,
        };
        assert_eq!([0, 0, 0, 5].map(|t| g.allow(t)), [true, true, false, true]);
    }
}
